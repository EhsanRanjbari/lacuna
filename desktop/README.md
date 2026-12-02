# Lacuna desktop

A small note program. A system-wide shortcut shows a note panel at the pointer.

## Use

- `Ctrl+Alt+N` shows or hides the panel at the pointer. Assign this combination to a mouse button.
- `Enter` saves the note. `Shift+Enter` makes a new line. `Esc` discards the text and closes the panel.
- After each saved note, the selected color moves to the next one. A click on a color dot sets the color for the next note only.
- In the list of notes, the pencil icon on a note lets you change its text. `Enter` saves, `Shift+Enter` makes a new line, `Esc` cancels.
- The icon in the notification area opens the list of notes. A right-click shows the menu.
- The notes are in `%APPDATA%\dev.lacuna.notes\notes.json`.

To change the shortcut, edit the line below `// Change the key combination here.` in `src-tauri/src/main.rs`.

## Build (on Windows)

1. Install the Microsoft C++ Build Tools with the workload "Desktop development with C++".
2. Install Rust: `winget install Rustlang.Rustup`
3. Install the Tauri command: `cargo install tauri-cli --version "^2" --locked`
4. Clone the repository to a Windows drive, for example `C:\dev\lacuna`. A build on the WSL network path is slow and can fail.
5. In the `desktop` folder:
   - `cargo tauri dev` builds and starts the program for a test.
   - `cargo tauri build` makes `src-tauri\target\release\lacuna.exe`.

Node.js is not necessary. The files in `src` are plain HTML, CSS and JavaScript.
