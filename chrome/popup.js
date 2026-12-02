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
      dot.addEventListener("click", () => {
        color = c;
        chrome.storage.local.set({ color });
        renderColors();
      });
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
      del.addEventListener("click", () => {
        notes = notes.filter((n) => n.id !== note.id);
        saveNotes();
      });

      li.append(p, time, del);
      return li;
    })
  );
  emptyEl.hidden = notes.length > 0;
  countEl.textContent = notes.length ? String(notes.length) : "";
}

function saveNotes() {
  chrome.storage.local.set({ notes });
  renderNotes();
}

form.addEventListener("submit", (event) => {
  event.preventDefault();
  const value = text.value.trim();
  if (!value) return;
  notes.push({ id: crypto.randomUUID(), text: value, color, time: Date.now() });
  text.value = "";
  saveNotes();
  text.focus();
});

text.addEventListener("keydown", (event) => {
  if (event.key === "Enter" && (event.ctrlKey || event.metaKey)) {
    form.requestSubmit();
  }
});

chrome.storage.local.get({ notes: [], color: COLORS[0] }, (data) => {
  notes = data.notes;
  color = data.color;
  renderColors();
  renderNotes();
});
