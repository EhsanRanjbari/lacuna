#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod acp;
mod harness;
mod opencode;

use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    str::FromStr,
    sync::{
        atomic::{AtomicBool, Ordering},
        Mutex,
    },
    thread,
    time::Duration,
    time::{SystemTime, UNIX_EPOCH},
};

use serde::{Deserialize, Serialize};
use tauri::{
    menu::{CheckMenuItem, Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Emitter, LogicalSize, Manager, PhysicalPosition, PhysicalSize, State, WebviewWindow,
    WebviewWindowBuilder, WindowEvent,
};
use tauri_plugin_autostart::{MacosLauncher, ManagerExt};
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};
use tauri_plugin_opener::OpenerExt;

const EDGE_MARGIN: f64 = 8.0;
// The size of the floating panel in logical pixels. tauri.conf.json has the small size also,
// and panel.css has the small height minus the padding.
const PANEL_WIDTH: f64 = 340.0;
const PANEL_HEIGHT: f64 = 140.0;
const PANEL_LIST_HEIGHT: f64 = 420.0;
const PANEL_CHAT_HEIGHT: f64 = 520.0;
// The column of agent avatars at the edge of the floating panel, in logical pixels.
// avatars.css has the same width and pitch.
const AVATARS_WIDTH: f64 = 52.0;
const AVATAR_PITCH: f64 = 48.0;
// The time that the focus needs to come back to the panel after a click on an avatar.
const FOCUS_RETURN: Duration = Duration::from_millis(120);
const HIDDEN_ARG: &str = "--hidden";
const DEFAULT_SHORTCUT: &str = "Control+Alt+KeyN";
const KEY_NOT_USABLE: &str = "This key cannot be used. Try a different key.";
const NOT_AVAILABLE: &str =
    "This combination is not available. Another program or Windows uses it.";

#[derive(Clone, Serialize, Deserialize)]
struct Note {
    id: u64,
    text: String,
    color: String,
    time: u64,
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Data {
    notes: Vec<Note>,
    color: String,
    // Modifiers and a key code, for example "Control+Alt+KeyN". Empty means the default.
    shortcut: String,
    opencode: opencode::Settings,
}

impl Data {
    fn shortcut(&self) -> &str {
        if self.shortcut.is_empty() {
            DEFAULT_SHORTCUT
        } else {
            &self.shortcut
        }
    }
}

// The view below the text box of the floating panel: None when the panel is small. When the
// panel is tall, the first value is the distance in physical pixels that the panel moved up to
// make room above the text box, and the second value is the tall height in logical pixels.
struct PanelList(Mutex<Option<(f64, f64)>>);

// What the column of avatars shows. The floating panel owns these values.
#[derive(Clone, Serialize, Deserialize)]
struct AvatarsView {
    agents: Vec<harness::Agent>,
    // The id of the agent that has the mark.
    current: String,
    // The agent works, so a click must not change it.
    locked: bool,
    // The column opened now. The backend sets this value.
    #[serde(default)]
    fresh: bool,
    // The looks that the user selected: the id of an agent and the number of its look.
    // The backend sets this value.
    #[serde(default)]
    looks: BTreeMap<String, u8>,
}

// The column of avatars: the number of avatars that it shows (None when it is closed), and
// whether the panel has the keyboard focus.
struct Avatars {
    count: Mutex<Option<u32>>,
    panel_focused: AtomicBool,
}

// The registered shortcut, or the reason why none is registered.
struct Hotkey(Mutex<Result<Shortcut, String>>);

#[derive(Serialize)]
struct ShortcutInfo {
    shortcut: String,
    error: Option<String>,
}

fn parse_shortcut(text: &str) -> Result<Shortcut, String> {
    Shortcut::from_str(text).map_err(|_| KEY_NOT_USABLE.to_string())
}

fn register_shortcut(app: &AppHandle, shortcut: Shortcut) -> Result<(), String> {
    app.global_shortcut()
        .register(shortcut)
        .map_err(|_| NOT_AVAILABLE.to_string())
}

struct Store {
    path: PathBuf,
    data: Mutex<Data>,
}

impl Store {
    fn update(&self, app: &AppHandle, change: impl FnOnce(&mut Data)) -> Result<(), String> {
        let mut data = self.data.lock().unwrap();
        // Change a copy, and keep it only after the file write is successful.
        let mut next = data.clone();
        change(&mut next);
        let json = serde_json::to_string_pretty(&next).map_err(|e| e.to_string())?;
        fs::write(&self.path, json).map_err(|e| e.to_string())?;
        *data = next;
        let _ = app.emit("data-changed", ());
        Ok(())
    }
}

#[tauri::command]
fn get_data(store: State<Store>) -> Data {
    store.data.lock().unwrap().clone()
}

#[tauri::command]
fn add_note(
    app: AppHandle,
    store: State<Store>,
    text: String,
    color: String,
) -> Result<(), String> {
    let time = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|e| e.to_string())?
        .as_millis() as u64;
    store.update(&app, |data| {
        data.notes.push(Note {
            id: time,
            text,
            color,
            time,
        })
    })
}

#[tauri::command]
fn delete_note(app: AppHandle, store: State<Store>, id: u64) -> Result<(), String> {
    store.update(&app, |data| data.notes.retain(|note| note.id != id))
}

#[tauri::command]
fn update_note(app: AppHandle, store: State<Store>, id: u64, text: String) -> Result<(), String> {
    if !store
        .data
        .lock()
        .unwrap()
        .notes
        .iter()
        .any(|note| note.id == id)
    {
        return Err("note not found".into());
    }
    store.update(&app, |data| {
        if let Some(note) = data.notes.iter_mut().find(|note| note.id == id) {
            note.text = text;
        }
    })
}

#[tauri::command]
fn set_color(app: AppHandle, store: State<Store>, color: String) -> Result<(), String> {
    store.update(&app, |data| data.color = color)
}

#[tauri::command]
fn get_shortcut(store: State<Store>, hotkey: State<Hotkey>) -> ShortcutInfo {
    let shortcut = store.data.lock().unwrap().shortcut().to_string();
    let error = hotkey.0.lock().unwrap().clone().err();
    ShortcutInfo { shortcut, error }
}

// Keep this command not async. It then runs on the main thread, where a register call
// cannot block while the lock is held.
#[tauri::command]
fn set_shortcut(
    app: AppHandle,
    store: State<Store>,
    hotkey: State<Hotkey>,
    shortcut: String,
) -> Result<(), String> {
    let new = parse_shortcut(&shortcut)?;
    let mut active = hotkey.0.lock().unwrap();
    let old = active.clone().ok();
    if old != Some(new) {
        register_shortcut(&app, new)?;
    }
    if let Err(error) = store.update(&app, |data| data.shortcut = shortcut) {
        if old != Some(new) {
            let _ = app.global_shortcut().unregister(new);
        }
        return Err(error);
    }
    // If this fails, the old shortcut also stays active. The handler accepts the two.
    if let Some(old) = old.filter(|old| *old != new) {
        let _ = app.global_shortcut().unregister(old);
    }
    *active = Ok(new);
    Ok(())
}

fn is_text_path(path: &Path) -> bool {
    path.extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("txt"))
}

// The extension of the file selects the form. All extensions but "txt" get Markdown.
fn write_export(path: &Path, markdown: &str, text: &str) -> Result<(), String> {
    let content = if is_text_path(path) { text } else { markdown };
    fs::write(path, content).map_err(|e| e.to_string())
}

// Returns false when the user closes the dialog without a file.
// This command is async, because the dialog must not block the main thread.
#[tauri::command]
async fn export_notes(
    app: AppHandle,
    markdown: String,
    text: String,
    file_name: String,
) -> Result<bool, String> {
    let mut dialog = app
        .dialog()
        .file()
        .set_file_name(file_name)
        .add_filter("Markdown", &["md"])
        .add_filter("Text", &["txt"]);
    if let Some(main) = app.get_webview_window("main") {
        dialog = dialog.set_parent(&main);
    }
    let Some(file) = dialog.blocking_save_file() else {
        return Ok(false);
    };
    let path = file.into_path().map_err(|e| e.to_string())?;
    write_export(&path, &markdown, &text)?;
    Ok(true)
}

// Where the list goes: above the text box or below it, and the height of the panel with the list.
// The list goes below if the large panel has room there, then above if it has room there.
// If it has room on neither side, it takes the side with more room and a smaller height.
fn list_placement(
    top: f64,
    small: f64,
    large: f64,
    area_top: f64,
    area_bottom: f64,
) -> (bool, f64) {
    let room_below = area_bottom - top;
    let room_above = top + small - area_top;
    if room_below >= large {
        (false, large)
    } else if room_above >= large {
        (true, large)
    } else if room_above > room_below {
        (true, room_above.max(small))
    } else {
        (false, room_below.max(small))
    }
}

// Moves the panel back to the small size and to the place that it had before it grew.
fn shrink_panel(panel: &WebviewWindow, grown: &mut Option<(f64, f64)>) {
    let scale = panel.scale_factor().unwrap_or(1.0);
    if let (Ok(position), Some((up, _))) = (panel.outer_position(), *grown) {
        if up > 0.0 {
            let y = position.y as f64 + up;
            let _ = panel.set_position(PhysicalPosition::new(position.x as f64, y));
        }
    }
    let _ = panel.set_size(PhysicalSize::new(PANEL_WIDTH * scale, PANEL_HEIGHT * scale));
    *grown = None;
}

// The left edge of the column of avatars: adjacent to the right edge of the panel, or to its
// left edge if the monitor has no room at the right. The second value is true for the left.
fn avatars_x(panel_x: f64, panel_width: f64, width: f64, monitor_right: f64) -> (f64, bool) {
    let right = panel_x + panel_width;
    if right + width > monitor_right {
        (panel_x - width, true)
    } else {
        (right, false)
    }
}

// Puts the column of avatars at the edge of the panel, if the column is open.
fn place_avatars(app: &AppHandle) {
    let Some(count) = *app.state::<Avatars>().count.lock().unwrap() else {
        return;
    };
    let (Some(panel), Some(avatars)) = (
        app.get_webview_window("panel"),
        app.get_webview_window("avatars"),
    ) else {
        return;
    };
    // The inner area is the card that the user sees. The outer area of the window has an
    // edge at the left, at the right and at the bottom that does not show.
    let (Ok(position), Ok(size)) = (panel.inner_position(), panel.inner_size()) else {
        return;
    };
    let scale = panel.scale_factor().unwrap_or(1.0);
    let width = AVATARS_WIDTH * scale;
    // The column is not taller than its avatars: an empty part would take clicks.
    let height = (count as f64 * AVATAR_PITCH).min(size.height as f64 / scale);
    let monitor_right = panel
        .current_monitor()
        .ok()
        .flatten()
        .map(|monitor| monitor.position().x as f64 + monitor.size().width as f64)
        .unwrap_or(f64::MAX);
    let (x, left) = avatars_x(position.x as f64, size.width as f64, width, monitor_right);
    // A logical size: the window can be on a monitor with a different scale until it moves.
    let _ = avatars.set_size(LogicalSize::new(AVATARS_WIDTH, height));
    let _ = avatars.set_position(PhysicalPosition::new(x, position.y as f64));
    let _ = app.emit_to("avatars", "avatars-side", left);
}

// Hides the floating panel and the column of avatars.
fn hide_panel_windows(app: &AppHandle) {
    *app.state::<Avatars>().count.lock().unwrap() = None;
    for label in ["avatars", "panel"] {
        if let Some(window) = app.get_webview_window(label) {
            let _ = window.hide();
        }
    }
}

// Shows the column of avatars with these values, or hides it with no values.
#[tauri::command]
fn set_avatars(
    app: AppHandle,
    window: WebviewWindow,
    store: State<Store>,
    view: Option<AvatarsView>,
) -> Result<(), String> {
    if window.label() != "panel" {
        return Err("This window cannot show the agents.".into());
    }
    let Some(avatars) = app.get_webview_window("avatars") else {
        return Err("The agents window is not available.".into());
    };
    let Some(mut view) = view.filter(|view| !view.agents.is_empty()) else {
        *app.state::<Avatars>().count.lock().unwrap() = None;
        let _ = avatars.hide();
        return Ok(());
    };
    // The panel can hide during the call that read the agents.
    if !window.is_visible().unwrap_or(false) {
        return Ok(());
    }
    view.fresh = app
        .state::<Avatars>()
        .count
        .lock()
        .unwrap()
        .replace(view.agents.len() as u32)
        .is_none();
    view.looks = store.data.lock().unwrap().opencode.avatars.clone();
    let _ = app.emit_to("avatars", "avatars-view", &view);
    place_avatars(&app);
    if view.fresh {
        let _ = avatars.show();
        // The panel hides when it loses the focus, so the focus must stay there.
        let _ = window.set_focus();
    }
    Ok(())
}

// A right click on an avatar: keeps the look that the user selected for the agent.
#[tauri::command]
fn set_agent_avatar(
    app: AppHandle,
    window: WebviewWindow,
    store: State<Store>,
    agent: String,
    look: u8,
) -> Result<(), String> {
    if window.label() != "avatars" {
        return Err("This window cannot change an avatar.".into());
    }
    let mut settings = store.data.lock().unwrap().opencode.clone();
    settings.set_avatar(&agent, look)?;
    store.update(&app, |data| data.opencode = settings)
}

// A click on an avatar: tells the floating panel which agent the user selected.
#[tauri::command]
fn pick_agent(app: AppHandle, window: WebviewWindow, agent: String) -> Result<(), String> {
    if window.label() != "avatars" || agent.len() > 80 {
        return Err("This window cannot select an agent.".into());
    }
    app.emit_to("panel", "agent-picked", agent)
        .map_err(|error| error.to_string())
}

// Sets what the floating panel shows below the text box: "none", "list" (the notes) or "chat"
// (the conversation with OpenCode). The text box stays at its place on the screen.
// Returns true if the view is above the text box.
#[tauri::command]
fn set_panel_view(app: AppHandle, list: State<PanelList>, view: String) -> bool {
    let above = resize_panel(&app, &list, &view);
    place_avatars(&app);
    above
}

fn resize_panel(app: &AppHandle, list: &PanelList, view: &str) -> bool {
    let Some(panel) = app.get_webview_window("panel") else {
        return false;
    };
    let tall = match view {
        "list" => PANEL_LIST_HEIGHT,
        "chat" => PANEL_CHAT_HEIGHT,
        _ => PANEL_HEIGHT,
    };
    let mut grown = list.0.lock().unwrap();
    if let Some((up, height)) = *grown {
        if height == tall {
            return up > 0.0;
        }
        // A different tall size starts from the small panel again.
        shrink_panel(&panel, &mut grown);
    }
    if tall == PANEL_HEIGHT {
        return false;
    }

    let scale = panel.scale_factor().unwrap_or(1.0);
    let width = PANEL_WIDTH * scale;
    let small = PANEL_HEIGHT * scale;
    let large = tall * scale;
    let (mut above, mut height) = (false, large);
    if let (Ok(position), Ok(Some(monitor))) = (panel.outer_position(), panel.current_monitor()) {
        let area_top = monitor.position().y as f64 + EDGE_MARGIN;
        let area_bottom = monitor.position().y as f64 + monitor.size().height as f64 - EDGE_MARGIN;
        let top = position.y as f64;
        (above, height) = list_placement(top, small, large, area_top, area_bottom);
        if above {
            let y = top + small - height;
            let _ = panel.set_position(PhysicalPosition::new(position.x as f64, y));
        }
    }
    let _ = panel.set_size(PhysicalSize::new(width, height));
    *grown = Some((if above { height - small } else { 0.0 }, tall));
    above
}

#[tauri::command]
fn set_opencode_settings(
    app: AppHandle,
    store: State<Store>,
    enabled: bool,
    folder: String,
    model: String,
    kind: Option<harness::Kind>,
) -> Result<(), String> {
    let settings = {
        let data = store.data.lock().unwrap();
        // A page that does not give the harness keeps the one of the file.
        data.opencode
            .changed(enabled, &folder, &model, kind.unwrap_or(data.opencode.kind))
    };
    settings.validate()?;
    // With the feature off, the password of OpenCode must not stay in memory.
    if !settings.enabled {
        app.state::<opencode::Connection>().clear();
    }
    // The agent program runs only for the harness that is selected and on.
    let stop = !settings.enabled || settings.kind != harness::Kind::ClaudeCode;
    store.update(&app, |data| data.opencode = settings)?;
    if stop {
        app.state::<acp::Client>().stop();
    }
    Ok(())
}

// The settings, if this window can use the agent now.
fn opencode_settings(window: &WebviewWindow, store: &Store) -> Result<opencode::Settings, String> {
    let settings = store.data.lock().unwrap().opencode.clone();
    opencode::check_caller(window.label(), &settings)?;
    Ok(settings)
}

// Runs a call to the agent program on a thread that can wait.
async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(work)
        .await
        .map_err(|_| "The call to the agent program failed.".to_string())?
}

// What the harness of the settings can do for the panel.
#[tauri::command]
fn harness_features(
    window: WebviewWindow,
    store: State<Store>,
) -> Result<harness::Features, String> {
    Ok(opencode_settings(&window, &store)?.kind.features())
}

// Sends the text to the session of the agent, or to a new session if there is none.
// Returns the id of the session and the id of the prompt.
#[tauri::command]
async fn harness_send(
    window: WebviewWindow,
    store: State<'_, Store>,
    connection: State<'_, opencode::Connection>,
    client: State<'_, acp::Client>,
    text: String,
    session: Option<String>,
    agent: Option<String>,
) -> Result<harness::Sent, String> {
    let settings = opencode_settings(&window, &store)?;
    let text = text.trim().to_string();
    if text.is_empty() {
        return Err("There is no text to send.".into());
    }
    match settings.kind {
        harness::Kind::OpenCode => {
            // The agent is for a new session only. A session that exists keeps its agent.
            let agent = agent.filter(|_| session.is_none());
            opencode::send(
                &connection,
                &settings,
                &text,
                session.as_deref(),
                agent.as_deref(),
            )
            .await
        }
        harness::Kind::ClaudeCode => {
            let client = client.inner().clone();
            // The agent is for a new session only. A session that exists keeps its agent.
            let agent = agent.filter(|_| session.is_none());
            blocking(move || client.send(&settings, &text, session.as_deref(), agent.as_deref()))
                .await
        }
    }
}

// The agents that the user can select for the session, or for a new session.
#[tauri::command]
async fn harness_agents(
    window: WebviewWindow,
    store: State<'_, Store>,
    connection: State<'_, opencode::Connection>,
    client: State<'_, acp::Client>,
    session: Option<String>,
) -> Result<Vec<harness::Agent>, String> {
    let settings = opencode_settings(&window, &store)?;
    match settings.kind {
        harness::Kind::OpenCode => {
            opencode::agents(&connection, &settings, session.as_deref()).await
        }
        harness::Kind::ClaudeCode => {
            let client = client.inner().clone();
            blocking(move || client.agents(&settings, session.as_deref())).await
        }
    }
}

#[tauri::command]
async fn harness_set_agent(
    window: WebviewWindow,
    store: State<'_, Store>,
    connection: State<'_, opencode::Connection>,
    client: State<'_, acp::Client>,
    session: String,
    agent: String,
) -> Result<(), String> {
    let settings = opencode_settings(&window, &store)?;
    match settings.kind {
        harness::Kind::OpenCode => {
            opencode::set_agent(&connection, &settings, &session, &agent).await
        }
        harness::Kind::ClaudeCode => {
            let client = client.inner().clone();
            blocking(move || client.set_agent(&session, &agent)).await
        }
    }
}

// Reads the conversation of a session of the agent.
#[tauri::command]
async fn harness_conversation(
    window: WebviewWindow,
    store: State<'_, Store>,
    connection: State<'_, opencode::Connection>,
    client: State<'_, acp::Client>,
    session: String,
) -> Result<harness::Conversation, String> {
    match opencode_settings(&window, &store)?.kind {
        harness::Kind::OpenCode => opencode::conversation(&connection, &session).await,
        // A read of the memory: it does not wait for the agent program.
        harness::Kind::ClaudeCode => client.conversation(&session),
    }
}

// The newest sessions of the agent, from all folders.
#[tauri::command]
async fn harness_sessions(
    window: WebviewWindow,
    store: State<'_, Store>,
    connection: State<'_, opencode::Connection>,
    client: State<'_, acp::Client>,
) -> Result<Vec<harness::SessionRow>, String> {
    match opencode_settings(&window, &store)?.kind {
        harness::Kind::OpenCode => opencode::sessions(&connection).await,
        harness::Kind::ClaudeCode => {
            let client = client.inner().clone();
            blocking(move || client.sessions()).await
        }
    }
}

// The user selected a session of the list. OpenCode has its sessions ready. Claude Code
// loads the session, and the session that showed before stops.
#[tauri::command]
async fn harness_open(
    window: WebviewWindow,
    store: State<'_, Store>,
    client: State<'_, acp::Client>,
    session: String,
) -> Result<(), String> {
    if opencode_settings(&window, &store)?.kind == harness::Kind::ClaudeCode {
        let client = client.inner().clone();
        blocking(move || client.open(&session)).await?;
    }
    Ok(())
}

// The panel does not show the session any more. A session of OpenCode continues in
// OpenCode. The work of a session of Claude Code stops: the connection has one session.
#[tauri::command]
async fn harness_close(
    window: WebviewWindow,
    store: State<'_, Store>,
    client: State<'_, acp::Client>,
    session: String,
) -> Result<(), String> {
    if opencode_settings(&window, &store)?.kind == harness::Kind::ClaudeCode {
        let client = client.inner().clone();
        blocking(move || {
            client.close(&session);
            Ok(())
        })
        .await?;
    }
    Ok(())
}

// Answers a permission request of the agent: "once", "always" or "reject".
#[tauri::command]
async fn harness_reply(
    window: WebviewWindow,
    store: State<'_, Store>,
    connection: State<'_, opencode::Connection>,
    client: State<'_, acp::Client>,
    session: String,
    request: String,
    decision: String,
) -> Result<(), String> {
    match opencode_settings(&window, &store)?.kind {
        harness::Kind::OpenCode => {
            opencode::reply(&connection, &session, &request, &decision).await
        }
        harness::Kind::ClaudeCode => {
            let client = client.inner().clone();
            blocking(move || client.reply(&session, &request, &decision)).await
        }
    }
}

const LINK_LIMIT: usize = 2000;
const LINK_REFUSED: &str = "The link cannot be opened.";

// The address of a link in an answer, in the form that goes to the system. An answer is
// not safe text, so only a web address with a host is accepted.
fn link_address(url: &str) -> Result<String, String> {
    if url.len() > LINK_LIMIT {
        return Err(LINK_REFUSED.into());
    }
    let parsed = tauri::Url::parse(url).map_err(|_| LINK_REFUSED)?;
    let web = matches!(parsed.scheme(), "http" | "https");
    let host = parsed.host_str().is_some_and(|host| !host.is_empty());
    // The parser writes a quote or a space as a code. This is a second barrier for the
    // command line of the browser.
    let address = parsed.as_str();
    if !web || !host || address.contains(['"', ' ']) {
        return Err(LINK_REFUSED.into());
    }
    Ok(address.into())
}

// Opens a link of an answer in the default browser.
#[tauri::command]
fn open_link(app: AppHandle, url: String) -> Result<(), String> {
    let address = link_address(&url)?;
    app.opener()
        .open_url(address, None::<&str>)
        .map_err(|_| LINK_REFUSED.to_string())
}

#[tauri::command]
fn hide_panel(app: AppHandle) {
    hide_panel_windows(&app);
}

fn show_main(app: &AppHandle) {
    if let Some(main) = app.get_webview_window("main") {
        let _ = main.unminimize();
        let _ = main.show();
        let _ = main.set_focus();
    }
}

fn toggle_panel(app: &AppHandle) {
    let Some(panel) = app.get_webview_window("panel") else {
        return;
    };
    if panel.is_visible().unwrap_or(false) {
        hide_panel_windows(app);
        return;
    }

    // Each open starts with the small panel, without the list and without the avatars.
    hide_panel_windows(app);
    *app.state::<PanelList>().0.lock().unwrap() = None;
    let _ = panel.set_size(LogicalSize::new(PANEL_WIDTH, PANEL_HEIGHT));

    if let Ok(cursor) = app.cursor_position() {
        let (mut x, mut y) = (cursor.x, cursor.y);
        // Keep the panel fully on the monitor that has the pointer.
        if let (Ok(Some(monitor)), Ok(size)) = (app.monitor_from_point(x, y), panel.outer_size()) {
            let left = monitor.position().x as f64 + EDGE_MARGIN;
            let top = monitor.position().y as f64 + EDGE_MARGIN;
            let right = monitor.position().x as f64 + monitor.size().width as f64
                - size.width as f64
                - EDGE_MARGIN;
            let bottom = monitor.position().y as f64 + monitor.size().height as f64
                - size.height as f64
                - EDGE_MARGIN;
            x = x.min(right).max(left);
            y = y.min(bottom).max(top);
        }
        let _ = panel.set_position(PhysicalPosition::new(x, y));
    }

    let _ = panel.show();
    let _ = panel.set_focus();
    let _ = app.emit("panel-open", ());
}

fn main() {
    tauri::Builder::default()
        // Two instances would each write their own copy of the notes file.
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            show_main(app);
        }))
        .plugin(tauri_plugin_dialog::init())
        // Only open_link uses it: the pages have no permission to open something themselves,
        // and the plugin puts no click handler into them.
        .plugin(
            tauri_plugin_opener::Builder::new()
                .open_js_links_on_click(false)
                .build(),
        )
        .plugin(tauri_plugin_autostart::init(
            MacosLauncher::LaunchAgent,
            Some(vec![HIDDEN_ARG]),
        ))
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(|app, _shortcut, event| {
                    if event.state() == ShortcutState::Pressed {
                        toggle_panel(app);
                    }
                })
                .build(),
        )
        .setup(|app| {
            let dir = app.path().app_data_dir()?;
            fs::create_dir_all(&dir)?;
            let path = dir.join("notes.json");
            // A damaged file stops the start, so that the next save cannot erase it.
            let data = match fs::read_to_string(&path) {
                Ok(json) => serde_json::from_str(&json)?,
                Err(_) => Data::default(),
            };
            let hotkey = parse_shortcut(data.shortcut()).and_then(|shortcut| {
                register_shortcut(app.handle(), shortcut)?;
                Ok(shortcut)
            });
            let no_shortcut = hotkey.is_err();
            app.manage(Hotkey(Mutex::new(hotkey)));
            app.manage(PanelList(Mutex::new(None)));
            app.manage(Avatars {
                count: Mutex::new(None),
                panel_focused: AtomicBool::new(false),
            });
            app.manage(opencode::Connection::default());
            app.manage(acp::Client::default());
            app.manage(Store {
                path,
                data: Mutex::new(data),
            });

            // The windows are made here, after the data is ready. Tauri makes the windows
            // of the configuration before this function runs, and a page that loaded
            // quickly then asked for the data too early and stayed empty.
            // Only the windows with "create": false: Tauri made the others already.
            let windows: Vec<_> = app
                .config()
                .app
                .windows
                .iter()
                .filter(|window| !window.create)
                .cloned()
                .collect();
            for config in windows {
                WebviewWindowBuilder::from_config(app.handle(), &config)?.build()?;
            }

            let notes_item = MenuItem::with_id(app, "notes", "Notes", true, None::<&str>)?;
            let autostart_item = CheckMenuItem::with_id(
                app,
                "autostart",
                "Start with Windows",
                true,
                app.autolaunch().is_enabled().unwrap_or(false),
                None::<&str>,
            )?;
            let quit_item = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&notes_item, &autostart_item, &quit_item])?;

            TrayIconBuilder::new()
                .icon(app.default_window_icon().unwrap().clone())
                .tooltip("Lacuna")
                .menu(&menu)
                .show_menu_on_left_click(false)
                .on_menu_event(move |app, event| match event.id.as_ref() {
                    "notes" => show_main(app),
                    "autostart" => {
                        let manager = app.autolaunch();
                        let enable = !manager.is_enabled().unwrap_or(false);
                        let result = if enable {
                            manager.enable()
                        } else {
                            manager.disable()
                        };
                        let _ = autostart_item.set_checked(result.is_ok() == enable);
                    }
                    "quit" => app.exit(0),
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = event
                    {
                        show_main(tray.app_handle());
                    }
                })
                .build(app)?;

            // Without a shortcut, the window is the only way to set one.
            if no_shortcut || !std::env::args().any(|arg| arg == HIDDEN_ARG) {
                show_main(app.handle());
            }
            Ok(())
        })
        .on_window_event(|window, event| match (window.label(), event) {
            ("panel", WindowEvent::Focused(focused)) => {
                let app = window.app_handle();
                let avatars = app.state::<Avatars>();
                avatars.panel_focused.store(*focused, Ordering::SeqCst);
                if *focused {
                    return;
                }
                if avatars.count.lock().unwrap().is_none() {
                    hide_panel_windows(app);
                    return;
                }
                // With the avatars open, a click on an avatar can take the focus for a
                // moment. Hide only if the focus did not come back.
                let app = app.clone();
                thread::spawn(move || {
                    thread::sleep(FOCUS_RETURN);
                    if !app.state::<Avatars>().panel_focused.load(Ordering::SeqCst) {
                        hide_panel_windows(&app);
                    }
                });
            }
            ("avatars", WindowEvent::Focused(true)) => {
                if let Some(panel) = window.app_handle().get_webview_window("panel") {
                    let _ = panel.set_focus();
                }
            }
            ("main", WindowEvent::CloseRequested { api, .. }) => {
                api.prevent_close();
                let _ = window.hide();
            }
            _ => {}
        })
        .invoke_handler(tauri::generate_handler![
            get_data,
            add_note,
            delete_note,
            update_note,
            set_color,
            get_shortcut,
            set_shortcut,
            export_notes,
            set_panel_view,
            set_opencode_settings,
            harness_features,
            harness_send,
            harness_conversation,
            harness_reply,
            harness_close,
            harness_open,
            harness_sessions,
            hide_panel,
            harness_agents,
            harness_set_agent,
            set_avatars,
            pick_agent,
            set_agent_avatar,
            open_link
        ])
        .build(tauri::generate_context!())
        .expect("error while running Lacuna")
        .run(|app, event| {
            // The agent program must not stay in WSL after Lacuna ends.
            if let tauri::RunEvent::Exit = event {
                if let Some(client) = app.try_state::<acp::Client>() {
                    client.stop();
                }
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_web_address_with_a_host_opens() {
        assert_eq!(
            link_address("https://example.com/a?b=1#c").unwrap(),
            "https://example.com/a?b=1#c"
        );
        assert_eq!(
            link_address("HTTP://Example.com").unwrap(),
            "http://example.com/"
        );
        // A quote and a space go to the system as codes, not as they are.
        let address = link_address("https://example.com/a b?q=\"x\" y#\"z\"").unwrap();
        assert!(!address.contains(['"', ' ']), "{address}");
        for refused in [
            "",
            "example.com",
            "/relative",
            "javascript:alert(1)",
            "data:text/html,x",
            "file:///C:/Windows/System32/calc.exe",
            "mailto:a@b.c",
            "ms-settings:display",
            "https://",
            "C:\\Windows\\System32\\calc.exe",
            "\\\\server\\share\\file.exe",
        ] {
            assert!(link_address(refused).is_err(), "{refused}");
        }
        let long = format!("https://example.com/{}", "a".repeat(LINK_LIMIT));
        assert!(link_address(&long).is_err());
    }

    // The notes window sends these forms. Each one must be a valid shortcut.
    #[test]
    fn parses_the_combinations_from_the_window() {
        for text in [
            DEFAULT_SHORTCUT,
            "Control+Shift+KeyJ",
            "Alt+Digit1",
            "Super+Shift+KeyZ",
            "Control+Alt+Shift+Super+F5",
            "F13",
            "F24",
            "Control+Space",
            "Alt+ArrowUp",
            "Control+Numpad1",
            "Control+Backquote",
        ] {
            assert!(parse_shortcut(text).is_ok(), "{text}");
        }
    }

    #[test]
    fn rejects_text_that_is_not_a_combination() {
        for text in ["", "bogus", "Control+Alt", "Control+IntlBackslash"] {
            assert_eq!(
                parse_shortcut(text),
                Err(KEY_NOT_USABLE.to_string()),
                "{text}"
            );
        }
    }

    #[test]
    fn only_the_txt_extension_selects_the_text_form() {
        for name in ["a.txt", "a.TXT", "a.md.txt"] {
            assert!(is_text_path(Path::new(name)), "{name}");
        }
        for name in ["a.md", "a.txt.md", "a", "txt", "a.text"] {
            assert!(!is_text_path(Path::new(name)), "{name}");
        }
    }

    #[test]
    fn the_export_writes_the_form_of_the_extension() {
        let dir = std::env::temp_dir().join(format!("lacuna-test-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        for (name, expected) in [("notes.md", "markdown"), ("notes.TXT", "text")] {
            let path = dir.join(name);
            write_export(&path, "markdown", "text").unwrap();
            assert_eq!(fs::read_to_string(&path).unwrap(), expected, "{name}");
        }
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_export_reports_a_write_error() {
        let path = std::env::temp_dir()
            .join("lacuna-test-missing-folder")
            .join("notes.md");
        assert!(write_export(&path, "markdown", "text").is_err());
    }

    #[test]
    fn the_avatars_go_right_of_the_panel_or_left_at_the_monitor_edge() {
        assert_eq!(avatars_x(100.0, 340.0, 52.0, 1920.0), (440.0, false));
        assert_eq!(avatars_x(1528.0, 340.0, 52.0, 1920.0), (1868.0, false));
        assert_eq!(avatars_x(1572.0, 340.0, 52.0, 1920.0), (1520.0, true));
        // A monitor at the left of the main one has negative positions.
        assert_eq!(avatars_x(-380.0, 340.0, 52.0, 0.0), (-432.0, true));
    }

    #[test]
    fn the_list_goes_below_then_above_then_to_the_side_with_more_room() {
        // A monitor area from 8 to 1072, a small panel of 140 and a large panel of 420.
        assert_eq!(
            list_placement(100.0, 140.0, 420.0, 8.0, 1072.0),
            (false, 420.0)
        );
        assert_eq!(
            list_placement(652.0, 140.0, 420.0, 8.0, 1072.0),
            (false, 420.0)
        );
        assert_eq!(
            list_placement(653.0, 140.0, 420.0, 8.0, 1072.0),
            (true, 420.0)
        );
        assert_eq!(
            list_placement(932.0, 140.0, 420.0, 8.0, 1072.0),
            (true, 420.0)
        );
        // A monitor area from 8 to 472 has room for the large panel on neither side.
        assert_eq!(
            list_placement(100.0, 140.0, 420.0, 8.0, 472.0),
            (false, 372.0)
        );
        assert_eq!(
            list_placement(250.0, 140.0, 420.0, 8.0, 472.0),
            (true, 382.0)
        );
        // The panel never becomes smaller than the small panel.
        assert_eq!(
            list_placement(400.0, 140.0, 420.0, 390.0, 472.0),
            (true, 150.0)
        );
        assert_eq!(
            list_placement(400.0, 140.0, 420.0, 395.0, 410.0),
            (true, 145.0)
        );
        assert_eq!(
            list_placement(10.0, 140.0, 420.0, 8.0, 100.0),
            (true, 142.0)
        );
    }

    #[test]
    fn an_empty_stored_shortcut_means_the_default() {
        assert_eq!(Data::default().shortcut(), DEFAULT_SHORTCUT);
    }
}
