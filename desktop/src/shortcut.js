const KEY_LABELS = { Control: "Ctrl", Super: "Win" };
const MODIFIER_KEYS = ["Control", "Alt", "Shift", "Meta", "AltGraph"];

function keyLabel(token) {
  return KEY_LABELS[token] || token.replace(/^(Key|Digit)(?=.$)/, "");
}

// Windows registers a shortcut by the letter on the key, but event.code is the key position.
// For letters and digits, keyCode follows the keyboard layout.
function keyToken(event) {
  const k = event.keyCode;
  if ((k >= 65 && k <= 90) || (k >= 48 && k <= 57)) {
    return (k >= 65 ? "Key" : "Digit") + String.fromCharCode(k);
  }
  return event.code;
}

// Returns the combination of a keydown event as text, for example "Control+Alt+KeyN".
// Returns "" while only modifier keys are down, and null for a combination that is not permitted.
function shortcutFromEvent(event) {
  if (MODIFIER_KEYS.includes(event.key)) return "";
  const token = keyToken(event);
  // Without Ctrl, Alt or Win, the shortcut would block that key in all programs.
  const valid =
    token && (event.ctrlKey || event.altKey || event.metaKey || /^F(1[3-9]|2[0-4])$/.test(token));
  if (!valid) return null;
  return [
    event.ctrlKey && "Control",
    event.altKey && "Alt",
    event.shiftKey && "Shift",
    event.metaKey && "Super",
    token,
  ]
    .filter(Boolean)
    .join("+");
}
