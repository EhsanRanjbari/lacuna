(() => {
  const PANEL_CSS = `
    :host {
      all: initial;
      position: fixed;
      z-index: 2147483647;
    }
    * { box-sizing: border-box; }
    .panel {
      width: 280px;
      padding: 10px;
      border-radius: 14px;
      background: var(--accent);
      color: #17171a;
      box-shadow: 0 8px 30px rgba(0, 0, 0, 0.3);
      font: 13px/1.45 system-ui, -apple-system, "Segoe UI", sans-serif;
      transition: background 0.15s;
    }
    textarea {
      display: block;
      width: 100%;
      padding: 9px;
      border: 0;
      border-radius: 9px;
      background: rgba(255, 255, 255, 0.4);
      color: inherit;
      font: inherit;
      resize: none;
      outline: none;
    }
    textarea::placeholder { color: rgba(23, 23, 26, 0.55); }
    .bar {
      display: flex;
      align-items: center;
      justify-content: space-between;
      margin-top: 9px;
    }
    .colors { display: flex; gap: 8px; }
    .dot {
      width: 18px;
      height: 18px;
      padding: 0;
      border: 2px solid #fff;
      border-radius: 50%;
      background: var(--c);
      cursor: pointer;
    }
    .dot[aria-checked="true"] { box-shadow: 0 0 0 2px #17171a; }
    .save {
      padding: 5px 13px;
      border: 0;
      border-radius: 8px;
      background: #17171a;
      color: #fff;
      font: inherit;
      font-weight: 600;
      cursor: pointer;
    }
  `;

  let pointer = null;
  let host = null;

  document.addEventListener(
    "mousemove",
    (event) => {
      pointer = { x: event.clientX, y: event.clientY };
    },
    { capture: true, passive: true }
  );

  function closePanel() {
    if (!host) return;
    host.remove();
    host = null;
    document.removeEventListener("mousedown", onOutsideMouseDown, true);
  }

  function onOutsideMouseDown(event) {
    if (event.target !== host) closePanel();
  }

  async function openPanel() {
    const data = await chrome.storage.local.get({ color: COLORS[0] });
    let color = data.color;

    host = document.createElement("div");
    const root = host.attachShadow({ mode: "closed" });

    const style = document.createElement("style");
    style.textContent = PANEL_CSS;

    const panel = document.createElement("div");
    panel.className = "panel";

    const text = document.createElement("textarea");
    text.rows = 3;
    text.placeholder = "Write a note…";

    const bar = document.createElement("div");
    bar.className = "bar";

    const colors = document.createElement("div");
    colors.className = "colors";

    const save = document.createElement("button");
    save.type = "button";
    save.className = "save";
    save.textContent = "Save";
    save.title = "Enter";

    function renderColors() {
      colors.replaceChildren(
        ...COLORS.map((c) => {
          const dot = document.createElement("button");
          dot.type = "button";
          dot.className = "dot";
          dot.style.setProperty("--c", c);
          dot.setAttribute("role", "radio");
          dot.setAttribute("aria-checked", String(c === color));
          dot.addEventListener("click", () => {
            color = c;
            chrome.storage.local.set({ color });
            renderColors();
            text.focus();
          });
          return dot;
        })
      );
      panel.style.setProperty("--accent", color);
    }

    async function submit() {
      const value = text.value.trim();
      if (!value) return;
      const { notes } = await chrome.storage.local.get({ notes: [] });
      notes.push({ id: crypto.randomUUID(), text: value, color, time: Date.now() });
      await chrome.storage.local.set({ notes });
      closePanel();
    }

    save.addEventListener("click", submit);

    // Keep keystrokes away from the page's own shortcuts.
    for (const type of ["keydown", "keyup", "keypress"]) {
      panel.addEventListener(type, (event) => {
        event.stopPropagation();
        if (type !== "keydown") return;
        if (event.key === "Escape") {
          closePanel();
        } else if (event.key === "Enter" && !event.shiftKey && event.target === text) {
          event.preventDefault();
          submit();
        }
      });
    }

    renderColors();
    bar.append(colors, save);
    panel.append(text, bar);
    root.append(style, panel);
    document.documentElement.append(host);

    const margin = 8;
    const rect = host.getBoundingClientRect();
    const x = pointer ? pointer.x : (window.innerWidth - rect.width) / 2;
    const y = pointer ? pointer.y : (window.innerHeight - rect.height) / 3;
    const maxX = window.innerWidth - rect.width - margin;
    const maxY = window.innerHeight - rect.height - margin;
    host.style.left = `${Math.max(margin, Math.min(x, maxX))}px`;
    host.style.top = `${Math.max(margin, Math.min(y, maxY))}px`;

    document.addEventListener("mousedown", onOutsideMouseDown, true);
    text.focus();
  }

  chrome.runtime.onMessage.addListener((message, sender, sendResponse) => {
    if (message.type !== "lacuna-open") return;
    sendResponse(true);
    if (host) closePanel();
    else openPanel();
  });
})();
