# Changelog

This file lists the changes of the Lacuna desktop program for each version.
The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and the versions follow [Semantic Versioning](https://semver.org/).

The Chrome extension in `chrome/` is not part of the releases.

## [Unreleased]

## [0.4.0] - 2026-12-31

### Added

- A list of the agents of OpenCode at the edge of the floating panel. A click on an agent selects it for the session that shows, or for the next new session. The bar shows the name of the selected agent.
- Each agent shows as a pixel-art cat or dog. A right-click on an avatar changes its look.
- Claude Code as a second program for the agent mode, selected in the row "Agent" of the notes window. Lacuna starts it in WSL and talks to it with the Agent Client Protocol: prompts, answers, permission requests, the agents as avatars, and the list of sessions with a load of an old session.
- An answer of the agent shows its Markdown: headings, lists, tables, links and code blocks. A code block has a "Copy" button, and a link opens in the default browser.
- The text box of the agent mode shows the model that the session uses, as a small text in its bottom right corner.

### Changed

- The tooltip of an avatar shows only the name of the agent.
- A permission request shows "Always allow" only when the request has that answer, and the line below the buttons starts with "Always allow:".

## [0.3.0] - 2026-12-09

### Added

- An agent mode in the floating panel. It sends the text as a prompt to a session of OpenCode in WSL and shows the conversation: the prompts and the text answers of the agent. The mode is off until it is switched on in the notes window.
- When the agent or one of its subagents waits for a permission, the conversation shows the request with buttons to permit or reject it.
- A list of the sessions of the agent, from all folders. The user can open a session and continue it.

### Changed

- The floating panel is wider: 340 px, before 300 px.

### Fixed

- The notes window was empty after the start of the program until the first change of the notes. The windows are now made after the program has read the notes.

## [0.2.0] - 2026-12-07

### Added

- An orange note color, between amber and red.
- A search field in the notes window. It shows only the notes that contain all words of the search.
- Export of all notes as a Markdown file or a text file, with the small icon at the top left of the notes window.
- A list of all notes in the floating panel, with the small list icon next to the color dots. The notes can be edited and deleted there.

### Fixed

- A delete that fails now shows the error on the delete button. Before, nothing showed.

## [0.1.0] - 2026-12-03

The first release, for Windows.

### Added

- A floating note panel that shows at the pointer, in all programs, when you push a system-wide shortcut.
- A setting for the shortcut in the notes window. The default is `Ctrl+Alt+N`.
- Six note colors. After each saved note, the selected color moves to the next one.
- A list of notes, sorted by time, with edit and delete for each note.
- A glass theme that follows the light or dark setting of Windows.
- An icon in the notification area with a menu, which includes "Start with Windows".
- A guard that lets only one copy of the program run.

[0.4.0]: https://github.com/EhsanRanjbari/lacuna/releases/tag/v0.4.0
[0.3.0]: https://github.com/EhsanRanjbari/lacuna/releases/tag/v0.3.0
[0.2.0]: https://github.com/EhsanRanjbari/lacuna/releases/tag/v0.2.0
[0.1.0]: https://github.com/EhsanRanjbari/lacuna/releases/tag/v0.1.0
