const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;

const panel = document.querySelector(".panel");
const text = document.getElementById("text");
const colorsEl = document.getElementById("colors");
const save = document.getElementById("save");
const listButton = document.getElementById("list");
const notesEl = document.getElementById("notes");
const modeButton = document.getElementById("mode");
const modeLabel = document.getElementById("mode-label");

const MODE_TITLE = "Send to OpenCode (Ctrl+O)";

let color = COLORS[0];
let listOpen = false;
// The OpenCode feature is on in the settings.
let agentEnabled = false;
// The panel sends the text to OpenCode. If not, it saves the text as a note.
let agentMode = false;
let sending = false;
let agentError = "";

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
      dot.addEventListener("click", () => {
        color = c;
        invoke("set_color", { color });
        renderColors();
        text.focus();
      });
      return dot;
    })
  );
  panel.style.setProperty("--accent", color);
}

// The list of notes with edit and delete. The notes window uses the same code.
const list = createNotesList(notesEl, {
  invoke,
  onRender(shown) {
    if (shown.length > 0) return;
    const empty = document.createElement("li");
    empty.className = "empty";
    empty.textContent = "No notes yet.";
    notesEl.append(empty);
  },
  // After an edit or a delete, the next key must go to the text box again.
  onDone: () => text.focus(),
});

// The backend changes the size of the window. It answers true if the panel grew upward,
// because there was no room below. The list is then above the text box.
async function setListOpen(open) {
  if (open === listOpen) return;
  listOpen = open;
  if (open) {
    const data = await invoke("get_data");
    if (!listOpen) return;
    // An edit that could not close with the list, because its save was in progress, must not come back.
    list.cancelEdit();
    list.setNotes(data.notes);
  } else {
    list.cancelEdit();
  }
  const above = await invoke("set_panel_list", { open });
  if (open !== listOpen) return;
  panel.classList.toggle("list-above", open && above);
  notesEl.hidden = !open;
  listButton.setAttribute("aria-expanded", String(open));
}

// The backend shows the small panel at each open, so the page only sets its own state.
function resetList() {
  list.cancelEdit();
  listOpen = false;
  panel.classList.remove("list-above");
  notesEl.hidden = true;
  listButton.setAttribute("aria-expanded", "false");
}

listButton.addEventListener("click", () => {
  setListOpen(!listOpen);
  text.focus();
});

// A click in the list must not stop the typing. A text selection stays, so that the user can copy it.
notesEl.addEventListener("mouseup", (event) => {
  if (list.isEditing() || event.target.closest("button, textarea")) return;
  if (window.getSelection().isCollapsed) text.focus();
});

// An edit or a delete in the list changes the notes. Read them again while the list is open.
listen("data-changed", async () => {
  if (!listOpen) return;
  const data = await invoke("get_data");
  if (listOpen) list.setNotes(data.notes);
});

function renderMode() {
  modeButton.hidden = !agentEnabled;
  modeButton.title = agentMode ? "Write a note (Ctrl+O)" : MODE_TITLE;
  modeButton.setAttribute("aria-label", modeButton.title);
  modeButton.setAttribute("aria-pressed", String(agentMode));
  panel.classList.toggle("agent", agentMode);
  colorsEl.hidden = agentMode;
  listButton.hidden = agentMode;

  modeLabel.hidden = !agentMode;
  modeLabel.textContent = agentError || (sending ? "Sending…" : "OpenCode");
  modeLabel.title = agentError;
  modeLabel.classList.toggle("failed", agentError !== "");

  save.textContent = agentMode ? "Send" : "Save";
  save.disabled = sending;
  text.placeholder = agentMode ? "Ask OpenCode…" : "Write a note…";
}

// Changes between the note mode and the OpenCode mode. The text stays.
function setAgentMode(on) {
  if (sending || on === agentMode || (on && !agentEnabled)) return;
  agentMode = on;
  agentError = "";
  if (on) setListOpen(false);
  renderMode();
  text.focus();
}

async function load() {
  resetList();
  // Each open starts in the note mode, so that a note cannot go to an agent by accident.
  // A send that is in progress, or that failed while the panel was hidden, stays visible.
  if (!sending && !agentError) agentMode = false;
  renderMode();
  const data = await invoke("get_data");
  color = data.color || COLORS[0];
  agentEnabled = data.opencode.enabled;
  if (!agentEnabled && !sending) {
    agentMode = false;
    agentError = "";
  }
  renderColors();
  renderMode();
  text.focus();
}

// Sends the text to a new session of OpenCode.
async function sendPrompt() {
  const sent = text.value;
  if (sending || !sent.trim()) return;
  sending = true;
  agentError = "";
  renderMode();
  try {
    await invoke("send_to_opencode", { text: sent });
    // If the user changed the text during the send, the new text stays and the panel stays open.
    if (text.value === sent) {
      text.value = "";
      agentMode = false;
      invoke("hide_panel");
    }
  } catch (error) {
    agentError = String(error);
  } finally {
    sending = false;
    renderMode();
  }
}

async function submit() {
  if (agentMode) {
    sendPrompt();
    return;
  }
  const value = text.value.trim();
  if (!value) return;
  const next = nextColor(color);
  await invoke("add_note", { text: value, color });
  text.value = "";
  // The note is saved. A failure here loses only the color change.
  await invoke("set_color", { color: next }).catch(() => {});
  // Show the new color now, so that the next open does not show the old one for a moment.
  color = next;
  renderColors();
  invoke("hide_panel");
}

save.addEventListener("click", submit);

modeButton.addEventListener("click", () => setAgentMode(!agentMode));

// An error shows until the user changes the text.
text.addEventListener("input", () => {
  if (!agentError) return;
  agentError = "";
  renderMode();
});

document.addEventListener("keydown", (event) => {
  // Ctrl+O changes the mode. keyCode 79 is the key O on all keyboard layouts.
  if (event.ctrlKey && !event.altKey && !event.shiftKey && event.keyCode === 79) {
    event.preventDefault();
    // During an edit of a note in the list, the key does nothing, so that the edit is not lost.
    if (!event.repeat && !(listOpen && list.isEditing())) setAgentMode(!agentMode);
    return;
  }
  if (event.key === "Escape") {
    // A key that is held must not close the list and then discard the text.
    if (event.repeat) return;
    // During a send, the text must stay until the answer comes.
    if (sending) return;
    // From inside to outside: an open edit, then the list, then the panel.
    if (listOpen && list.isEditing()) {
      list.cancelEdit();
      text.focus();
      return;
    }
    if (listOpen) {
      setListOpen(false);
      text.focus();
      return;
    }
    text.value = "";
    agentError = "";
    invoke("hide_panel");
  } else if (event.key === "Enter" && !event.shiftKey && event.target === text) {
    event.preventDefault();
    // A held key that saved an edit in the list must not also save the text box.
    if (!event.repeat) submit();
  }
});

// The backend sends this event each time the shortcut shows the panel.
listen("panel-open", load);
load();
