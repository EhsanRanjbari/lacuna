const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;

const form = document.getElementById("form");
const text = document.getElementById("text");
const colorsEl = document.getElementById("colors");
const notesEl = document.getElementById("notes");
const emptyEl = document.getElementById("empty");
const countEl = document.getElementById("count");

let notes = [];
let color = COLORS[0];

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

function renderNotes() {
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

      const del = document.createElement("button");
      del.type = "button";
      del.textContent = "×";
      del.title = "Delete";
      del.addEventListener("click", () => invoke("delete_note", { id: note.id }));

      li.append(p, time, del);
      return li;
    })
  );
  emptyEl.hidden = notes.length > 0;
  countEl.textContent = notes.length ? String(notes.length) : "";
}

async function load() {
  const data = await invoke("get_data");
  notes = data.notes;
  color = data.color || COLORS[0];
  renderColors();
  renderNotes();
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
