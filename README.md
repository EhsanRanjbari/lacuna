# Lacuna

[![CI](https://github.com/EhsanRanjbari/lacuna/actions/workflows/ci.yml/badge.svg)](https://github.com/EhsanRanjbari/lacuna/actions/workflows/ci.yml)

Quick notes at the pointer. A shortcut shows a small panel, you write the note, and `Enter` saves it.

## Structure

| Folder | Content | Status |
|---|---|---|
| `desktop/` | Desktop program (Tauri). Windows first, macOS later. | In development |
| `chrome/` | Chrome extension. | Frozen at 0.3.0 |

The two versions keep their notes separately. There is no sync.

## Desktop program

See [`desktop/README.md`](desktop/README.md) for the build steps and the use.

## Chrome extension

1. Open `chrome://extensions` and set **Developer mode** to on.
2. Click **Load unpacked** and select the `chrome` folder.
3. In `chrome://extensions/shortcuts`, put a key combination in the row "Open a floating note at the pointer".

## License

MIT. See [`LICENSE`](LICENSE).

The desktop program includes the Inter font, which has the SIL Open Font License 1.1. See [`desktop/src/fonts/Inter-LICENSE.txt`](desktop/src/fonts/Inter-LICENSE.txt).
