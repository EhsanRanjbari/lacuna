const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;

const agentsEl = document.getElementById("agents");

const LOCKED_TEXT = "The agent works. Wait until it stops.";
// The ids of the tabs that show, to know when the list changed.
let shown = "";

function tabTitle(agent, locked) {
  const lines = [agent.name];
  const about = agent.description.split("\n")[0];
  if (about) lines.push(about);
  if (locked) lines.push(LOCKED_TEXT);
  return lines.join("\n");
}

function makeTab(agent, index) {
  const button = document.createElement("button");
  button.type = "button";
  button.className = "agent";
  button.setAttribute("role", "option");
  button.dataset.id = agent.id;
  button.style.animationDelay = `${Math.min(index, 8) * 30}ms`;
  button.textContent = agent.name.slice(0, 2);
  button.addEventListener("click", () => {
    if (button.getAttribute("aria-disabled") === "true") return;
    invoke("pick_agent", { agent: agent.id });
  });
  return button;
}

// The view: { agents: [{ id, name, description }], current, locked, fresh }.
function render(view) {
  const ids = JSON.stringify(view.agents.map((agent) => agent.id));
  // New tabs slide out again, so they are made only when the column opens or the list changes.
  if (view.fresh || ids !== shown) {
    shown = ids;
    agentsEl.replaceChildren(...view.agents.map(makeTab));
    agentsEl.scrollTop = 0;
  }
  [...agentsEl.children].forEach((button, index) => {
    const agent = view.agents[index];
    button.title = tabTitle(agent, view.locked);
    button.setAttribute("aria-selected", String(agent.id === view.current));
    button.setAttribute("aria-disabled", String(view.locked));
  });
}

listen("avatars-view", (event) => render(event.payload));

listen("avatars-side", (event) => {
  document.body.classList.toggle("left", event.payload === true);
});

// This window is only for the pointer: no context menu.
document.addEventListener("contextmenu", (event) => event.preventDefault());
