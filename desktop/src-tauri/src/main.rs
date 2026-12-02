#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::{
    fs,
    path::PathBuf,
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
use tauri_plugin_global_shortcut::{Code, GlobalShortcutExt, Modifiers, Shortcut, ShortcutState};

const EDGE_MARGIN: f64 = 8.0;
const HIDDEN_ARG: &str = "--hidden";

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
fn update_note(
    app: AppHandle,
    store: State<Store>,
    id: u64,
    text: String,
) -> Result<(), String> {
    if !store.data.lock().unwrap().notes.iter().any(|note| note.id == id) {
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
            app.manage(Store {
                path,
                data: Mutex::new(data),
            });

            // Change the key combination here.
            let shortcut = Shortcut::new(Some(Modifiers::CONTROL | Modifiers::ALT), Code::KeyN);
            app.global_shortcut().register(shortcut)?;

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

            if !std::env::args().any(|arg| arg == HIDDEN_ARG) {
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
            hide_panel
        ])
        .run(tauri::generate_context!())
        .expect("error while running Lacuna");
}
