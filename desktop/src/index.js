const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;

const form = document.getElementById("form");
const text = document.getElementById("text");
const colorsEl = document.getElementById("colors");
const notesEl = document.getElementById("notes");
const searchEl = document.getElementById("search");
const emptyEl = document.getElementById("empty");
const countEl = document.getElementById("count");
const exportEl = document.getElementById("export");
const keysEl = document.getElementById("keys");
const changeEl = document.getElementById("change");
const shortcutMessageEl = document.getElementById("shortcut-message");
const opencodeLabelEl = document.getElementById("opencode-label");
const opencodeStateEl = document.getElementById("opencode-state");
const opencodeToggleEl = document.getElementById("opencode-toggle");
const opencodeFieldsEl = document.getElementById("opencode-fields");
const opencodeFolderEl = document.getElementById("opencode-folder");
const opencodeModelEl = document.getElementById("opencode-model");
const opencodeKindEl = document.getElementById("opencode-kind");
const opencodeMessageEl = document.getElementById("opencode-message");

const EXPORT_ICON =
  '<svg viewBox="0 0 16 16" width="14" height="14" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M8 2v8"/><path d="M4.5 6.5L8 10l3.5-3.5"/><path d="M2.5 11v2.5h11V11"/></svg>';
const CHECK_ICON =
  '<svg viewBox="0 0 16 16" width="14" height="14" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M3 8.5l3.5 3.5L13 4.5"/></svg>';
const EXPORT_LABEL = "Export notes";
const EXPORT_DONE_MS = 1500;

let notes = [];
let color = COLORS[0];
let exporting = false;
let exportTimer = 0;
// The shortcut from the backend: { shortcut, error }. The error says why it is not active.
let shortcut = { shortcut: "", error: null };
let recording = false;
let shortcutMessage = "";
// The agent settings from the backend: { enabled, folder, model, kind }. The kind is the
// program of the agent: "opencode" or "claude-code".
let opencode = { enabled: false, folder: "", model: "", kind: "opencode" };
const KIND_NAMES = { opencode: "OpenCode", "claude-code": "Claude Code" };
// The user clicked "Turn on", but the folder is not valid yet. The fields show for the setup.
let opencodeSetup = false;
// The user opened the two fields with a click on the word "Agent".
let opencodeOpen = false;
let opencodeMessage = "";
// The last save failed. The fields then keep the text of the user, not the stored values.
let opencodeInvalid = false;
// The folder and the model of the save that was refused last.
let opencodeRefused = null;
// The number of times that the user closed the fields. A save that started before a close
// must not open the fields again with its error.
let opencodeCloses = 0;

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

// The list of notes with edit and delete. The floating panel uses the same code.
const list = createNotesList(notesEl, {
  invoke,
  // `shown` is the list after the search. `notes` has all notes.
  onRender(shown) {
    const searching = searchEl.value.trim() !== "";
    emptyEl.textContent = notes.length === 0 ? "No notes yet." : "No notes match.";
    emptyEl.hidden = shown.length > 0;
    exportEl.hidden = notes.length === 0;
    if (notes.length === 0) countEl.textContent = "";
    else if (searching) countEl.textContent = `${shown.length}/${notes.length}`;
    else countEl.textContent = String(notes.length);
  },
  // An edit that closes with no data change must also apply the search again.
  onDone: showNotes,
});

// Gives the list the notes that the search finds. All changes of the notes or the search come here.
function showNotes() {
  if (notes.length === 0) searchEl.value = "";
  searchEl.hidden = notes.length === 0;
  list.setNotes(notesToShow(notes, searchEl.value, list.editingId()));
}

searchEl.addEventListener("input", showNotes);

searchEl.addEventListener("keydown", (event) => {
  if (event.key === "Escape" && searchEl.value !== "") {
    event.preventDefault();
    searchEl.value = "";
    showNotes();
  }
});

document.addEventListener("keydown", (event) => {
  // keyToken gives the key by its position for letters, so this works with all keyboard layouts.
  const findKey = event.ctrlKey && !event.altKey && !event.shiftKey && keyToken(event) === "KeyF";
  if (!findKey) return;
  // The search of this window replaces the find bar of the web view.
  event.preventDefault();
  if (searchEl.hidden) return;
  searchEl.focus();
  searchEl.select();
});

function showExportState(icon, label, failed) {
  exportEl.innerHTML = icon;
  exportEl.title = label;
  exportEl.setAttribute("aria-label", label);
  exportEl.classList.toggle("failed", failed);
}

exportEl.addEventListener("click", async () => {
  // The save dialog is open during the backend call. A second click must not open a second one.
  if (exporting) return;
  exporting = true;
  clearTimeout(exportTimer);
  showExportState(EXPORT_ICON, EXPORT_LABEL, false);
  const now = Date.now();
  try {
    const saved = await invoke("export_notes", {
      markdown: exportMarkdown(notes, now),
      text: exportText(notes, now),
      fileName: exportFileName(now),
    });
    if (saved) {
      showExportState(CHECK_ICON, "The notes are exported", false);
      exportTimer = setTimeout(
        () => showExportState(EXPORT_ICON, EXPORT_LABEL, false),
        EXPORT_DONE_MS
      );
    }
  } catch (error) {
    // The error stays until the next click.
    showExportState(EXPORT_ICON, `The notes were not exported: ${error}`, true);
  } finally {
    exporting = false;
  }
});

showExportState(EXPORT_ICON, EXPORT_LABEL, false);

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

async function recordKey(event) {
  if (!recording) return;
  event.preventDefault();
  event.stopPropagation();
  if (event.repeat) return;
  if (event.key === "Escape") {
    stopRecording();
    return;
  }
  const combination = shortcutFromEvent(event);
  if (combination === "") return;
  if (combination === null) {
    shortcutMessage = "Use Ctrl, Alt or Win with one more key.";
    renderShortcut();
    return;
  }

  // The record mode ends before the backend call, so that a second key cannot start a second call.
  recording = false;
  try {
    await invoke("set_shortcut", { shortcut: combination });
    shortcutMessage = "";
  } catch (error) {
    shortcutMessage = String(error);
  }
  shortcut = await invoke("get_shortcut");
  renderShortcut();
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
// The record mode must not stay on when the user goes to a different field or window.
changeEl.addEventListener("blur", () => stopRecording());
window.addEventListener("blur", () => stopRecording());

function renderOpencode() {
  // The row names the program of the agent.
  const name = KIND_NAMES[opencode.kind] || KIND_NAMES.opencode;
  opencodeStateEl.textContent = `${name}, ${opencode.enabled ? "on" : "off"}`;
  opencodeToggleEl.textContent = opencode.enabled ? "Turn off" : "Turn on";
  // The fields show when the user opened them, during the setup, and for a value that was refused.
  const hidden = !opencodeOpen && !opencodeSetup && !opencodeInvalid;
  opencodeFieldsEl.hidden = hidden;
  opencodeLabelEl.setAttribute("aria-expanded", String(!hidden));
  // A field that the user is typing in, or that has a value that was refused, must not change.
  // A hidden field can still have the focus for a moment, but the user is not typing in it.
  const inUse = (field) => !hidden && document.activeElement === field;
  if (!opencodeInvalid) {
    if (!inUse(opencodeFolderEl)) opencodeFolderEl.value = opencode.folder;
    if (!inUse(opencodeModelEl)) opencodeModelEl.value = opencode.model;
    opencodeKindEl.value = opencode.kind in KIND_NAMES ? opencode.kind : "opencode";
  }
  // The model is a setting of OpenCode only.
  opencodeModelEl.hidden = opencodeKindEl.value !== "opencode";
  opencodeMessageEl.textContent = opencodeMessage;
  opencodeMessageEl.hidden = !opencodeMessage;
}

// Stores the settings. Returns true when the backend accepted them.
async function saveOpencode(next) {
  const closes = opencodeCloses;
  try {
    await invoke("set_opencode_settings", next);
    opencode = next;
    opencodeMessage = "";
    opencodeInvalid = false;
    opencodeRefused = null;
    // After the setup, the fields stay open, so that the user can also give the model.
    if (next.enabled && opencodeSetup) {
      opencodeSetup = false;
      opencodeOpen = true;
    }
    renderOpencode();
    return true;
  } catch (error) {
    if (closes !== opencodeCloses) return false;
    opencodeMessage = String(error);
    opencodeInvalid = true;
    opencodeRefused = next;
    renderOpencode();
    return false;
  }
}

// A press on one of the two buttons of the row must not move the focus out of one of the two
// fields. If it did, the field would save first, and the click would then act on a state that
// the user did not see. The focus of other elements moves as usual, for example to stop the
// shortcut record mode.
function keepFieldFocus(event) {
  if (opencodeFieldsEl.contains(document.activeElement)) event.preventDefault();
}

// A click on the word "Agent" opens and closes the two fields.
opencodeLabelEl.addEventListener("mousedown", keepFieldFocus);

opencodeLabelEl.addEventListener("click", async () => {
  if (opencodeFieldsEl.hidden) {
    opencodeOpen = true;
    renderOpencode();
    return;
  }
  // Text that the user changed is saved before the close. If it is refused, the fields stay
  // open with the message. A second click then discards the refused text.
  const fields = opencodeFields(opencode.enabled || opencodeSetup);
  const changed = fields.folder !== opencode.folder || fields.model !== opencode.model;
  const refused =
    opencodeRefused !== null &&
    fields.folder === opencodeRefused.folder &&
    fields.model === opencodeRefused.model;
  if (changed && !refused && !(await saveOpencode(fields))) return;

  opencodeCloses += 1;
  opencodeOpen = false;
  opencodeSetup = false;
  opencodeInvalid = false;
  opencodeRefused = null;
  opencodeMessage = "";
  renderOpencode();
});

// The values of the two fields, as the user wrote them.
function opencodeFields(enabled) {
  return {
    enabled,
    folder: opencodeFolderEl.value.trim(),
    model: opencodeModelEl.value.trim(),
    kind: opencodeKindEl.value,
  };
}

opencodeToggleEl.addEventListener("mousedown", keepFieldFocus);

opencodeToggleEl.addEventListener("click", async () => {
  if (opencode.enabled) {
    // "Turn off" must always work, so it uses the stored values and not the text of the fields.
    opencodeCloses += 1;
    opencodeSetup = false;
    opencodeInvalid = false;
    opencodeRefused = null;
    opencodeOpen = false;
    await saveOpencode({ ...opencode, enabled: false });
    return;
  }
  // The feature needs a folder. If it is refused, show the fields for the setup.
  // The feature then goes on when the folder is valid.
  if (await saveOpencode(opencodeFields(true))) return;
  opencodeSetup = true;
  renderOpencode();
  opencodeFolderEl.focus();
});

for (const field of [opencodeFolderEl, opencodeModelEl, opencodeKindEl]) {
  field.addEventListener("change", () => {
    // "Turn off" hides the fields, and a hidden field loses the focus. That must not save.
    if (opencodeFieldsEl.hidden) return;
    saveOpencode(opencodeFields(opencode.enabled || opencodeSetup));
  });
  if (field === opencodeKindEl) continue;
  field.addEventListener("keydown", (event) => {
    if (event.key === "Enter") field.blur();
  });
}

async function load() {
  let data;
  let info;
  try {
    [data, info] = await Promise.all([invoke("get_data"), invoke("get_shortcut")]);
  } catch (error) {
    // Without this text, the window would say "No notes yet." for notes that exist.
    emptyEl.textContent = `The notes did not load: ${error}`;
    emptyEl.hidden = false;
    return;
  }
  notes = data.notes;
  color = data.color || COLORS[0];
  shortcut = info;
  opencode = data.opencode;
  renderColors();
  showNotes();
  renderShortcut();
  renderOpencode();
}

form.addEventListener("submit", async (event) => {
  event.preventDefault();
  const value = text.value.trim();
  if (!value) return;
  const next = nextColor(color);
  await invoke("add_note", { text: value, color });
  text.value = "";
  text.focus();
  // The new note must be visible, also when it does not match the search.
  searchEl.value = "";
  showNotes();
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
