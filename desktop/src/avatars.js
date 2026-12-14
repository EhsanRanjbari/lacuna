const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;

const agentsEl = document.getElementById("agents");

const LOCKED_TEXT = "The agent works. Wait until it stops.";
const LOOK_TEXT = "Right-click: change the avatar.";
// The ids of the avatars that show, to know when the list changed.
let shown = "";
// The view that shows, and the look of each agent in it.
let current = null;
let looks = {};

function avatarTitle(agent, locked) {
  const lines = [agent.name];
  const about = agent.description.split("\n")[0];
  if (about) lines.push(about);
  if (locked) lines.push(LOCKED_TEXT);
  lines.push(LOOK_TEXT);
  return lines.join("\n");
}

function makeAvatar(agent, index) {
  const button = document.createElement("button");
  button.type = "button";
  button.className = "agent";
  button.setAttribute("role", "option");
  button.dataset.id = agent.id;
  button.style.animationDelay = `${Math.min(index, 8) * 30}ms`;
  const picture = document.createElement("img");
  picture.alt = "";
  picture.width = 32;
  picture.height = 32;
  picture.draggable = false;
  button.append(picture);
  button.addEventListener("click", () => {
    if (button.getAttribute("aria-disabled") === "true") return;
    invoke("pick_agent", { agent: agent.id });
  });
  // A right click gives the agent the next look, and the backend keeps it.
  button.addEventListener("contextmenu", async () => {
    const look = nextAvatarLook(looks, agent.id);
    try {
      await invoke("set_agent_avatar", { agent: agent.id, look });
    } catch {
      return;
    }
    if (!current) return;
    current.looks = { ...current.looks, [agent.id]: look };
    render({ ...current, fresh: false });
  });
  return button;
}

// The view: { agents: [{ id, name, description }], current, locked, fresh, looks }.
function render(view) {
  current = view;
  looks = avatarLooks(
    view.agents.map((agent) => agent.id),
    view.looks || {}
  );
  const ids = JSON.stringify(view.agents.map((agent) => agent.id));
  // New avatars slide out again, so they are made only when the column opens or the list changes.
  if (view.fresh || ids !== shown) {
    shown = ids;
    agentsEl.replaceChildren(...view.agents.map(makeAvatar));
    agentsEl.scrollTop = 0;
  }
  [...agentsEl.children].forEach((button, index) => {
    const agent = view.agents[index];
    button.title = avatarTitle(agent, view.locked);
    button.setAttribute("aria-label", agent.name);
    const { animal, hue } = avatarPicture(looks[agent.id]);
    const picture = button.firstChild;
    picture.src = `avatars/${animal}.png`;
    picture.style.filter = hue ? `hue-rotate(${hue}deg)` : "";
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
