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

function renderNotes(notes) {
  const sorted = [...notes].sort((a, b) => b.time - a.time);
  notesEl.replaceChildren(
    ...sorted.map((note) => {
      const li = document.createElement("li");
      li.className = "note";
      li.style.setProperty("--c", note.color);

      const p = document.createElement("p");
      p.textContent = note.text;

      const time = document.createElement("time");
      time.textContent = formatTime(note.time);

      li.append(p, time);
      return li;
    })
  );
  if (sorted.length === 0) {
    const empty = document.createElement("li");
    empty.className = "empty";
    empty.textContent = "No notes yet.";
    notesEl.append(empty);
  }
}

// The backend changes the size of the window. It answers true if the panel grew upward,
// because there was no room below. The list is then above the text box.
async function setListOpen(open) {
  if (open === listOpen) return;
  listOpen = open;
  if (open) {
    const data = await invoke("get_data");
    if (!listOpen) return;
    renderNotes(data.notes);
  }
  const above = await invoke("set_panel_list", { open });
  if (open !== listOpen) return;
  panel.classList.toggle("list-above", open && above);
  notesEl.hidden = !open;
  listButton.setAttribute("aria-expanded", String(open));
}

// The backend shows the small panel at each open, so the page only sets its own state.
function resetList() {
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
notesEl.addEventListener("mouseup", () => {
  if (window.getSelection().isCollapsed) text.focus();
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
    // With the list open, Esc closes only the list and keeps the text.
    if (listOpen) {
      setListOpen(false);
      text.focus();
      return;
    }
    text.value = "";
    invoke("hide_panel");
  } else if (event.key === "Enter" && !event.shiftKey && event.target === text) {
    event.preventDefault();
    submit();
  }
});

// The backend sends this event each time the shortcut shows the panel.
listen("panel-open", load);
load();
