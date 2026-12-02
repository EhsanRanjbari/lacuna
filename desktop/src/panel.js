const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;

const panel = document.querySelector(".panel");
const text = document.getElementById("text");
const colorsEl = document.getElementById("colors");
const save = document.getElementById("save");

let color = COLORS[0];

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

async function load() {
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
