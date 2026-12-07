# Lacuna desktop

A small note program. A system-wide shortcut shows a note panel at the pointer.

## Use

- The shortcut shows or hides the panel at the pointer. The default is `Ctrl+Alt+N`. Assign the combination to a mouse button.
- To change the shortcut, click **Change** at the bottom of the list of notes and push the new combination. It needs `Ctrl`, `Alt` or `Win` and one more key. `F13` to `F24` are also possible alone.
- `Enter` saves the note. `Shift+Enter` makes a new line. `Esc` discards the text and closes the panel.
- The list icon next to the color dots shows all notes in the panel, with the same edit and delete icons as in the list of notes. A second click or `Esc` closes the list. An edit that is open is discarded when the list or the panel closes.
- After each saved note, the selected color moves to the next one. A click on a color dot sets the color for the next note only.
- In the list of notes, the pencil icon on a note lets you change its text. `Enter` saves, `Shift+Enter` makes a new line, `Esc` cancels.
- The search field above the list of notes shows only the notes that contain all words that you write. `Ctrl+F` goes to the field, and `Esc` clears it. The export always has all notes.
- The small icon at the top left of the list of notes exports all notes into one file. In the "Save as" window, select the file type Markdown (`.md`) or Text (`.txt`).
- The icon in the notification area opens the list of notes. A right-click shows the menu.
- The notes are in `%APPDATA%\io.github.ehsanranjbari.lacuna\notes.json`.

## Build (on Windows)

1. Install the Microsoft C++ Build Tools with the workload "Desktop development with C++".
2. Install Rust: `winget install Rustlang.Rustup`
3. Install the Tauri command: `cargo install tauri-cli --version "^2" --locked`
4. Clone the repository to a Windows drive, for example `C:\dev\lacuna`. A build on the WSL network path is slow and can fail.
5. In the `desktop` folder:
   - `cargo tauri dev` builds and starts the program for a test. Quit an installed Lacuna first. The test build uses the same notes file, and only one copy of the program can run.
   - `cargo tauri build` makes the program `src-tauri\target\release\lacuna.exe` and the installer `src-tauri\target\release\bundle\nsis\Lacuna_<version>_x64-setup.exe`.

Node.js is not necessary for the build. The files in `src` are plain HTML, CSS and JavaScript.

## Checks

Each pull request runs these checks on GitHub. Run them before you push:

- In the `desktop` folder: `node --test "tests/*.test.js"` runs the JavaScript tests. Only these tests need Node.js.
- In the `desktop/src-tauri` folder:
  - `cargo fmt --check` checks the format of the Rust code. `cargo fmt` corrects it.
  - `cargo clippy --all-targets -- -D warnings` runs the Rust linter.
  - `cargo test` runs the Rust tests.
  - `cargo build` builds the program.
