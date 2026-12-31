# Lacuna

[![CI](https://github.com/EhsanRanjbari/lacuna/actions/workflows/ci.yml/badge.svg)](https://github.com/EhsanRanjbari/lacuna/actions/workflows/ci.yml)

Quick notes at the pointer. A shortcut shows a small panel, you write the note, and `Enter` saves it.

## Structure

| Folder | Content | Status |
|---|---|---|
| `desktop/` | Desktop program (Tauri). Windows first, macOS later. | In development |
| `chrome/` | Chrome extension. | Frozen at 0.3.0 |

The two versions keep their notes separately. There is no sync.

## Install

The program is for Windows 11. It needs the Microsoft Edge WebView2 Runtime, which Windows 11 has. Windows 10 is not tested.

1. Open the [Releases](https://github.com/EhsanRanjbari/lacuna/releases) page and download one of these files:
   - `Lacuna_<version>_x64-setup.exe`: the installer. It installs for your user only and does not need administrator rights.
   - `Lacuna_<version>_x64-portable.zip`: the program without an installer. Unpack it into a folder and start `lacuna.exe`.
2. Start the downloaded file: the installer, or `lacuna.exe` from the zip file. The program is not signed, thus Windows shows the message "Windows protected your PC". Click **More info**, then **Run anyway**.

   If the file does not start and no message shows, Windows blocked it because it is a download. Right-click the file, select **Properties**, select **Unblock**, and click **OK**. For the zip file, do this before you unpack it.
3. The installer can start Lacuna at the end. When Lacuna runs, its icon shows in the notification area.

Notes about the install:

- Your notes are in `%APPDATA%\io.github.ehsanranjbari.lacuna\notes.json`. The installer and the portable program use the same file.
- "Start with Windows" starts the copy of the program that you set it in. If you used the portable program before the installer, set "Start with Windows" to off there, and set it to on in the installed program.
- To uninstall, use **Apps** in the Windows settings. The uninstaller has a checkbox "Delete the application data". If you select it, your notes are deleted also.

See [`CHANGELOG.md`](CHANGELOG.md) for the changes of each version, and [`RELEASING.md`](RELEASING.md) for the steps to make a release.

## Desktop program

See [`desktop/README.md`](desktop/README.md) for the use and the build steps.

## Chrome extension

1. Open `chrome://extensions` and set **Developer mode** to on.
2. Click **Load unpacked** and select the `chrome` folder.
3. In `chrome://extensions/shortcuts`, put a key combination in the row "Open a floating note at the pointer".

## License

MIT. See [`LICENSE`](LICENSE).

The desktop program includes the Inter font, which has the SIL Open Font License 1.1. See [`desktop/src/fonts/Inter-LICENSE.txt`](desktop/src/fonts/Inter-LICENSE.txt).

The desktop program includes the Markdown parser marked, which has the MIT license. See [`desktop/src/vendor/marked-LICENSE.txt`](desktop/src/vendor/marked-LICENSE.txt).

The pictures of the agent avatars are by RainyViolets, who released them under CC0 1.0. See [`desktop/src/avatars/LICENSE.txt`](desktop/src/avatars/LICENSE.txt).
