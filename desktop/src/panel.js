const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;

const panel = document.querySelector(".panel");
const text = document.getElementById("text");
const colorsEl = document.getElementById("colors");
const save = document.getElementById("save");
const listButton = document.getElementById("list");
const notesEl = document.getElementById("notes");

let color = COLORS[0];
let listOpen = false;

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

async function load() {
  resetList();
  const data = await invoke("get_data");
  color = data.color || COLORS[0];
  renderColors();
  text.focus();
}

async function submit() {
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

document.addEventListener("keydown", (event) => {
  if (event.key === "Escape") {
    // A key that is held must not close the list and then discard the text.
    if (event.repeat) return;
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
