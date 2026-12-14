const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;

const agentsEl = document.getElementById("agents");

// A test list. The agents of the service come with the next change.
const AGENTS = [
  { id: "build", name: "Build" },
  { id: "plan", name: "Plan" },
  { id: "test-one", name: "Test one" },
  { id: "test-two", name: "Test two" },
];
let current = "";

function render() {
  agentsEl.replaceChildren(
    ...AGENTS.map((agent, index) => {
      const button = document.createElement("button");
      button.type = "button";
      button.className = "agent";
      button.setAttribute("role", "option");
      button.setAttribute("aria-selected", String(agent.id === current));
      button.style.animationDelay = `${index * 30}ms`;
      button.title = agent.name;
      button.textContent = agent.name.slice(0, 2);
      button.addEventListener("click", () => {
        current = agent.id;
        render();
        invoke("pick_agent", { agent: agent.id });
      });
      // A test of the right click: it changes the letters to capitals and back.
      button.addEventListener("contextmenu", (event) => {
        event.preventDefault();
        const text = button.textContent;
        button.textContent = text === text.toUpperCase() ? text.toLowerCase() : text.toUpperCase();
      });
      return button;
    }),
  );
}

listen("avatars-side", (event) => {
  document.body.classList.toggle("left", event.payload === true);
});

render();
