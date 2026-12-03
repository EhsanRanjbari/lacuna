#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::{
    fs,
    path::{Path, PathBuf},
    str::FromStr,
    sync::Mutex,
    time::{SystemTime, UNIX_EPOCH},
};

use serde::{Deserialize, Serialize};
use tauri::{
    menu::{CheckMenuItem, Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Emitter, Manager, PhysicalPosition, State, WindowEvent,
};
use tauri_plugin_autostart::{MacosLauncher, ManagerExt};
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};

const EDGE_MARGIN: f64 = 8.0;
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

#[tauri::command]
fn hide_panel(app: AppHandle) {
    if let Some(panel) = app.get_webview_window("panel") {
        let _ = panel.hide();
    }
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
        let _ = panel.hide();
        return;
    }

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
            app.manage(Store {
                path,
                data: Mutex::new(data),
            });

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
            ("panel", WindowEvent::Focused(false)) => {
                let _ = window.hide();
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
            hide_panel
        ])
        .run(tauri::generate_context!())
        .expect("error while running Lacuna");
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn an_empty_stored_shortcut_means_the_default() {
        assert_eq!(Data::default().shortcut(), DEFAULT_SHORTCUT);
    }
}
