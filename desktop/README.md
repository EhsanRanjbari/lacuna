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

## Agent

The floating panel can send a prompt to a coding agent and show the conversation. The program of the agent is [OpenCode](https://opencode.ai) or [Claude Code](https://claude.com/product/claude-code), in WSL on the same computer. This function is off by default. The text below is for OpenCode, where it does not say something different; the section "Claude Code" gives the differences.

To switch it on, open the list of notes and click **Turn on** in the row "Agent" at the bottom. A click on the word "Agent" shows and hides the settings:

- **Program:** OpenCode or Claude Code. After a change, the panel forgets the session that it shows. A session of Claude Code also stops. A session of OpenCode continues in OpenCode.
- **Folder:** the folder in WSL in which each new session works, for example `/home/you/project`. It must exist.
- **Model:** for OpenCode only. `provider/model`, or empty for the default model of OpenCode. OpenCode does not check this value when the session is made, so a wrong value shows only as an error in the session.

To send a prompt:

1. Open the panel with the shortcut. The panel always opens in the note mode.
2. Click the prompt icon next to the list icon, or push `Ctrl+O`. The panel changes its color and shows "Agent". The arrow at the same place, or `Ctrl+O`, goes back to the note. The send icon, or `Enter`, sends the prompt.
3. Write the prompt and push `Enter`. Lacuna makes a new session in OpenCode and sends the text.

The panel stays open, becomes taller, and shows the conversation: your prompts and the text answers of the agent. While the agent works, a line shows "Working…" with the tool that runs. Lacuna reads the conversation again each second.

- The next prompt goes to the same session. **+** starts a new session.
- The history icon shows the 30 sessions of OpenCode with the newest change, from all folders, without the sessions of subagents. A session whose agent works now has a green dot. A click on a session shows its conversation, and the next prompt goes to it. A session that you select keeps its own model; the model of the setting is for new sessions only.
- An answer of the agent shows its Markdown: headings, bold and italic text, lists, quotes, tables, links and code. A code block has a "Copy" button, and a wide code block or table has a scroll of its own. A click on a link opens it in the default browser; only `http` and `https` addresses open, and the panel hides when the browser comes to the front. HTML in an answer shows as text, and a picture shows as a link. A link text that is itself an address shows the address that opens. A line break in an answer stays a line break. Your prompts show as you wrote them.
- The bottom right corner of the text box shows the model that the session uses. It shows when the session exists: a new session has no model text until the first prompt is sent. For OpenCode it is the id of the model of the newest answer; for Claude Code it is the name of the model.
- The paw icon shows the agents of OpenCode as avatars at the right edge of the panel, or at the left edge if the screen has no room at the right. The avatars show the agents that can have a session of their own, for the folder of the session. An avatar is a pixel-art cat or dog, and its tooltip shows the name of the agent. Lacuna gives each agent an animal and a color from its name. A right-click on an avatar gives the agent the next of the 12 looks that no other agent has, and Lacuna keeps that selection. An automatic look can be different in a folder that has other agents; a look that you selected stays. With more than 12 agents, some agents have the same look. A click on an avatar selects that agent: for the session that shows, OpenCode uses it from the next prompt on; with no session, the next new session starts with it. The selected agent has a small mark below its avatar, and the bar shows its name in place of "Agent". The avatars are locked while the agent works or waits for a permission.
- The line below the bar shows the folder and the title of the session that the next prompt goes to. Look at it before you send: a session can be in a different project.
- When the panel closes, the agent continues to work. Open the panel again and push `Ctrl+O` to see the conversation. A dot on the prompt icon shows that a conversation is there.
- Lacuna forgets the session when it ends. The session stays in OpenCode.

What to know:

- The answers show as plain text. The panel shows the text of the newest 200 items of the session, and tool steps are items also.
- The agent works in the folder of the setting, with the permissions that OpenCode has there. If the agent, or one of its subagents, asks for a permission, the conversation shows "Permission required" with the commands or the paths. Answer with the buttons below the request:

  - **Allow once** permits this request only.
  - **Always allow** permits it and stores a rule in OpenCode for the project, so that the same request is not asked again. The panel shows what the rule is. To remove a rule, use OpenCode.
  - **Reject** refuses it.

  Only a click answers. No key does, while the focus is in the text box. The buttons are locked for half a second after a request shows or moves. A request that is too long for the panel (more than 20 lines or 1500 characters) can only be rejected in the panel; permit it in OpenCode. The notice shows only while the conversation is open, and not for a session that was moved to a different folder. If the agent asks a question, the panel shows "Working…" until you answer in OpenCode.
- Lacuna reads the address and the password of the OpenCode service from WSL and keeps them in its memory while it runs, or until you switch the function off. It does not write the password to a file.
- OpenCode must be in the default WSL distribution. The interface of OpenCode that Lacuna uses is experimental, so an update of OpenCode can stop this function.

### Claude Code

Lacuna starts Claude Code in WSL at the first prompt and talks to it with the [Agent Client Protocol](https://agentclientprotocol.com). OpenCode does not need to run.

What Claude Code needs in the default WSL distribution:

- Claude Code is installed, and you are logged in (`claude auth login`). Lacuna was not tested without an installed Claude Code.
- `node` 22 or newer and `npx` are on the path of an interactive shell. Lacuna starts the adapter `@agentclientprotocol/claude-agent-acp` with `npx`, in a fixed version. The first start downloads it and can need a minute; the bar shows "Starting the agent…".

The differences to OpenCode:

- Claude Code uses its default model.
- The paw icon shows the agents of Claude Code for the folder. Claude Code gives its agents only for a session, so the first click starts Claude Code and makes an empty session, which your first prompt then uses. The bar shows "Starting the agent…" in that time. An agent whose id has other characters than letters, digits and `_ - . /` does not show.
- The history icon shows the 30 sessions of Claude Code with the newest change, from all folders. The list also has the sessions that you made in the Claude Code terminal program. A click on a session loads its conversation ("Loading the session…"), and the next prompt goes to it. The panel shows the text of its newest 200 messages.
- Claude Code runs only while Lacuna runs. **Quit**, "Turn off" and a change of the program stop it and its session.
- **+**, and a click on a different session in the list, stop the work of the session that shows. The connection to Claude Code has one session at a time, so a turn that continues could not show its permission requests. The session stays in the list, and you can load it again. With OpenCode, the old session continues.
- Claude Code asks for a permission as your Claude Code settings say. With the permission mode "auto", tools can run with no request. Lacuna does not change that mode.
- A permission request shows the answers that Claude Code gives. "Always allow" shows only if the request has that answer, and the line below the buttons says what it permits. A request of more than 20 lines or 1500 characters can only be rejected, because Claude Code has no other place for the answer here.
- A second prompt must wait until the agent stops.
- Each new session of Claude Code uses more of the limits of your Claude plan than a next prompt in the same session. With API billing, it costs more money.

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
