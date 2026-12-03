const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;

const form = document.getElementById("form");
const text = document.getElementById("text");
const colorsEl = document.getElementById("colors");
const notesEl = document.getElementById("notes");
const emptyEl = document.getElementById("empty");
const countEl = document.getElementById("count");
const keysEl = document.getElementById("keys");
const changeEl = document.getElementById("change");
const shortcutMessageEl = document.getElementById("shortcut-message");

const PENCIL_ICON =
  '<svg viewBox="0 0 16 16" width="12" height="12" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M11 2.5l2.5 2.5L5.5 13l-3.2.7.7-3.2z"/><path d="M9.5 4l2.5 2.5"/></svg>';

let notes = [];
let color = COLORS[0];
// The note in edit mode: { id, text }. It is kept here because each data change rebuilds the list.
let editing = null;
let saving = false;
// The shortcut from the backend: { shortcut, error }. The error says why it is not active.
let shortcut = { shortcut: "", error: null };
let recording = false;
let shortcutMessage = "";

function formatTime(ms) {
  return new Date(ms).toLocaleString([], {
    month: "short",
    day: "numeric",
    hour: "2-digit",
    minute: "2-digit",
  });
}

function renderColors() {
  colorsEl.replaceChildren(
    ...COLORS.map((c) => {
      const dot = document.createElement("button");
      dot.type = "button";
      dot.className = "dot";
      dot.style.setProperty("--c", c);
      dot.setAttribute("role", "radio");
      dot.setAttribute("aria-checked", String(c === color));
      dot.setAttribute("aria-label", c);
      dot.addEventListener("click", () => invoke("set_color", { color: c }));
      return dot;
    })
  );
  document.documentElement.style.setProperty("--accent", color);
}

function renderEditor(li) {
  const area = document.createElement("textarea");
  area.className = "edit";
  area.value = editing.text;
  area.addEventListener("input", () => {
    editing.text = area.value;
    area.classList.remove("invalid");
    area.title = "";
  });
  area.addEventListener("keydown", (event) => {
    if (event.key === "Escape") {
      cancelEdit();
    } else if (event.key === "Enter" && !event.shiftKey) {
      event.preventDefault();
      saveEdit();
    }
  });

  const actions = document.createElement("div");
  actions.className = "actions";

  const cancel = document.createElement("button");
  cancel.type = "button";
  cancel.textContent = "Cancel";
  cancel.title = "Esc";
  cancel.addEventListener("click", cancelEdit);

  const save = document.createElement("button");
  save.type = "button";
  save.className = "primary";
  save.textContent = "Save";
  save.title = "Enter";
  save.addEventListener("click", saveEdit);

  actions.append(cancel, save);
  li.classList.add("editing");
  li.append(area, actions);
}

function renderNotes() {
  if (editing && !notes.some((note) => note.id === editing.id)) editing = null;

  // Keep the caret only if the user was in the editor. Do not take the focus from other fields.
  const active = document.activeElement;
  const selection =
    active && active.classList.contains("edit")
      ? [active.selectionStart, active.selectionEnd]
      : null;

  const sorted = [...notes].sort((a, b) => b.time - a.time);
  notesEl.replaceChildren(
    ...sorted.map((note) => {
      const li = document.createElement("li");
      li.className = "note";
      li.style.setProperty("--c", note.color);

      if (editing && editing.id === note.id) {
        renderEditor(li);
        return li;
      }

      const p = document.createElement("p");
      p.textContent = note.text;

      const time = document.createElement("time");
      time.textContent = formatTime(note.time);

      const edit = document.createElement("button");
      edit.type = "button";
      edit.className = "icon edit-button";
      edit.innerHTML = PENCIL_ICON;
      edit.title = "Edit";
      edit.setAttribute("aria-label", "Edit");
      edit.addEventListener("click", () => startEdit(note));

      const del = document.createElement("button");
      del.type = "button";
      del.className = "icon delete-button";
      del.textContent = "×";
      del.title = "Delete";
      del.addEventListener("click", () => invoke("delete_note", { id: note.id }));

      li.append(p, time, edit, del);
      return li;
    })
  );

  if (selection) {
    const area = notesEl.querySelector(".edit");
    if (area) {
      area.focus({ preventScroll: true });
      area.setSelectionRange(...selection);
    }
  }
  emptyEl.hidden = notes.length > 0;
  countEl.textContent = notes.length ? String(notes.length) : "";
}

function focusEditor() {
  const area = notesEl.querySelector(".edit");
  if (!area) return;
  area.focus();
  area.setSelectionRange(area.value.length, area.value.length);
}

function showEditError(message) {
  const area = notesEl.querySelector(".edit");
  if (!area) return;
  area.classList.add("invalid");
  area.title = message;
  area.focus();
}

async function startEdit(note) {
  // An open edit is saved first. If that save fails, it stays open and this one does not start.
  if (editing && !(await saveEdit())) return;
  editing = { id: note.id, text: note.text };
  renderNotes();
  focusEditor();
}

function cancelEdit() {
  if (saving) return;
  editing = null;
  renderNotes();
}

// Returns true when the edit mode is closed.
async function saveEdit() {
  if (!editing || saving) return false;
  const { id } = editing;
  const value = editing.text.trim();
  if (!value) {
    showEditError("A note cannot be empty. Use Cancel, or delete the note.");
    return false;
  }
  const note = notes.find((n) => n.id === id);
  if (note && note.text !== value) {
    saving = true;
    try {
      await invoke("update_note", { id, text: value });
      note.text = value;
    } catch (error) {
      showEditError(`The note was not saved: ${error}`);
      return false;
    } finally {
      saving = false;
    }
  }
  editing = null;
  renderNotes();
  return true;
}

const KEY_LABELS = { Control: "Ctrl", Super: "Win" };

function keyLabel(token) {
  return KEY_LABELS[token] || token.replace(/^(Key|Digit)(?=.$)/, "");
}

function renderShortcut() {
  if (recording) {
    keysEl.textContent = "Press the new combination…";
  } else {
    keysEl.replaceChildren(
      ...shortcut.shortcut.split("+").map((token) => {
        const kbd = document.createElement("kbd");
        kbd.textContent = keyLabel(token);
        return kbd;
      })
    );
  }
  changeEl.textContent = recording ? "Cancel" : "Change";
  changeEl.title = recording ? "Esc" : "";

  const message =
    shortcutMessage || (shortcut.error ? `This shortcut is not active. ${shortcut.error}` : "");
  shortcutMessageEl.textContent = message;
  shortcutMessageEl.hidden = !message;
}

function stopRecording(message = "") {
  if (!recording) return;
  recording = false;
  shortcutMessage = message;
  renderShortcut();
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

async function recordKey(event) {
  if (!recording) return;
  event.preventDefault();
  event.stopPropagation();
  if (event.repeat) return;
  if (event.key === "Escape") {
    stopRecording();
    return;
  }
  if (["Control", "Alt", "Shift", "Meta", "AltGraph"].includes(event.key)) return;

  const token = keyToken(event);
  // Without Ctrl, Alt or Win, the shortcut would block that key in all programs.
  const valid =
    token && (event.ctrlKey || event.altKey || event.metaKey || /^F(1[3-9]|2[0-4])$/.test(token));
  if (!valid) {
    shortcutMessage = "Use Ctrl, Alt or Win with one more key.";
    renderShortcut();
    return;
  }

  const combination = [
    event.ctrlKey && "Control",
    event.altKey && "Alt",
    event.shiftKey && "Shift",
    event.metaKey && "Super",
    token,
  ]
    .filter(Boolean)
    .join("+");
  try {
    await invoke("set_shortcut", { shortcut: combination });
    shortcut = await invoke("get_shortcut");
    stopRecording();
  } catch (error) {
    stopRecording(String(error));
  }
}

changeEl.addEventListener("click", () => {
  if (recording) {
    stopRecording();
    return;
  }
  recording = true;
  shortcutMessage = "";
  renderShortcut();
});

document.addEventListener("keydown", recordKey, true);
window.addEventListener("blur", () => stopRecording());

async function load() {
  const [data, info] = await Promise.all([invoke("get_data"), invoke("get_shortcut")]);
  notes = data.notes;
  color = data.color || COLORS[0];
  shortcut = info;
  renderColors();
  renderNotes();
  renderShortcut();
}

form.addEventListener("submit", async (event) => {
  event.preventDefault();
  const value = text.value.trim();
  if (!value) return;
  const next = nextColor(color);
  await invoke("add_note", { text: value, color });
  text.value = "";
  text.focus();
  // The note is saved. A failure here loses only the color change.
  await invoke("set_color", { color: next }).catch(() => {});
});

text.addEventListener("keydown", (event) => {
  if (event.key === "Enter" && event.ctrlKey) {
    form.requestSubmit();
  }
});

// The backend sends this event after each change, from this window or from the panel.
listen("data-changed", load);
load();
