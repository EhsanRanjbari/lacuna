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
const newButton = document.getElementById("new-session");
const chatEl = document.getElementById("chat");
const sessionsButton = document.getElementById("sessions-button");
const agentsButton = document.getElementById("agents-button");
const sessionsEl = document.getElementById("sessions");
const sessionHead = document.getElementById("session-head");
const modelEl = document.getElementById("model");

const MODE_TITLE = "Ask the agent (Ctrl+O)";
const POLL_MS = 1000;
const SESSIONS_MS = 3000;
// After a send, the agent must start in this time. If not, the panel stops the wait.
const START_LIMIT_MS = 15000;

let color = COLORS[0];
// What shows below the text box: "none", "list" (the notes), "chat" (the conversation) or
// "sessions" (the list of the sessions of the agent).
let view = "none";
// The column of avatars at the edge of the panel shows.
let avatarsOpen = false;
// The agent of the session, or the agent for the next new session. Empty is the default agent.
let agentId = "";
// The agents that the user can select: [{ id, name, description }]. null: not read yet.
let agents = null;
// The session for which the agents were read: its folder decides which agents there are.
// undefined: the agents must be read again.
let agentsFor;
// The values that the column of avatars got last.
let avatarsSent = "null";
// Counts the changes of the agent, to drop a read that started before a change.
let agentChanges = 0;
// A change of the agent of the session is in progress.
let agentBusy = false;
// The folder of the settings. A new session works in it.
let agentFolder = "";
// The program of the agent in the settings: "opencode" or "claude-code".
let agentKind = "opencode";
// What that program can do for the panel. A control with no function does not show.
const ALL_FEATURES = { sessions: true, agents: true, default_agent: "build" };
let features = ALL_FEATURES;
// The rows of the list of sessions: { id, title, folder, updated, active }.
let sessionRows = [];
let sessionsTimer = 0;
let sessionsBusy = false;
// The content of the list of sessions at the last render.
let sessionsShown = "";
// The list was read with success after it opened. Before that, "no rows" means "not known yet".
let sessionsLoaded = false;
// The agent function is on in the settings.
let agentEnabled = false;
// The panel sends the text to the agent. If not, it saves the text as a note.
let agentMode = false;
let sending = false;
// The send starts the program of the agent first, which needs more time.
let starting = false;
// A text for the bar while a call waits for the program of the agent, for example a start.
let waitText = "";
// The number of close calls that the program of the agent did not answer yet.
let closing = 0;
let agentError = "";
// The session of OpenCode that the next prompt goes to. null makes a new session.
let sessionId = null;
// The conversation from the backend:
// { messages, status, activity, idle, error, permissions, subagents }.
const EMPTY_CHAT = {
  title: "",
  folder: "",
  agent: "",
  model: "",
  messages: [],
  status: "done",
  activity: "",
  idle: "",
  error: "",
  permissions: [],
  subagents: false,
};
let chat = EMPTY_CHAT;
// Prompts that were sent, but that OpenCode did not put into the conversation yet.
let pendingPrompts = [];
// The agent works, or a prompt was sent and the agent did not start yet.
let working = false;
let pollTimer = 0;
let pollBusy = false;
// The values at the last send: the id of the newest "stopped" item, and the time.
let idleAtSend = "";
let sentAt = 0;
// The agent was seen at work after the last send.
let ranSinceSend = false;
// A send failed while the panel was hidden. The next open then stays in the agent mode,
// so that the user sees the error and the text.
let keepMode = false;
// The content of the conversation at the last render.
let chatShown = "";
// The elements of the messages that show, by the id of the message.
const messageItems = new Map();
const COPIED_MS = 1500;
// The ids of the permission requests that the conversation showed at the last render.
let noticed = [];

// The requests that the user answered from the panel. OpenCode needs a moment to take them
// out of its list, and a read that was in progress can still have them.
const answered = new Set();
// The requests with an answer on its way.
const replying = new Set();
// The answer buttons do not work until this time. A request can show, or move, at the place
// where the user clicks for a different reason.
const BUTTON_LOCK_MS = 500;
let lockedUntil = 0;
let lockTimer = 0;

// The permission requests that wait for an answer of the user.
function openRequests() {
  return chat.permissions.filter((request) => !answered.has(request.id));
}

// The agent, or one of its subagents, waits for a permission of the user.
function waiting() {
  return openRequests().length > 0;
}

function buttonsLocked() {
  return Date.now() < lockedUntil;
}

// Sends the answer of the user to OpenCode: "once", "always" or "reject".
async function replyPermission(id, decision) {
  if (buttonsLocked() || replying.has(id) || !sessionId) return;
  const session = sessionId;
  replying.add(id);
  agentError = "";
  renderChat();
  renderMode();
  try {
    await invoke("harness_reply", { session, request: id, decision });
    // The user started a new session during the reply. The result is not for this state.
    if (session !== sessionId) return;
    answered.add(id);
    // The agent continues now, so the conversation is read again.
    working = true;
    startPoll();
  } catch (error) {
    if (session === sessionId) agentError = String(error);
  } finally {
    replying.delete(id);
    renderChat();
    renderMode();
    // A button that is not active loses the focus. The next key must go to the text box.
    text.focus();
  }
}

function answerButton(request, label, decision, primary) {
  const button = document.createElement("button");
  button.type = "button";
  button.textContent = label;
  if (primary) button.className = "primary";
  button.disabled = buttonsLocked() || replying.has(request.id);
  button.addEventListener("click", () => replyPermission(request.id, decision));
  return button;
}

// The permission requests with their answer buttons.
function permissionNotice() {
  const notice = document.createElement("div");
  notice.className = "chat-notice";
  const title = document.createElement("strong");
  title.textContent = "Permission required";
  notice.append(title);
  for (const request of openRequests()) {
    const head = document.createElement("div");
    head.textContent = request.agent ? `${request.action} (${request.agent}):` : `${request.action}:`;
    notice.append(head);
    for (const resource of request.resources) {
      const line = document.createElement("div");
      line.className = "resource";
      line.textContent = `- ${resource}`;
      notice.append(line);
    }
    if (request.more > 0) {
      const more = document.createElement("div");
      more.className = "resource";
      more.textContent = `- and ${request.more} more`;
      notice.append(more);
    }

    const answers = document.createElement("div");
    answers.className = "answers";
    if (request.complete) {
      answers.append(answerButton(request, "Allow once", "once", true));
      // Not each request has this answer.
      if (request.always) answers.append(answerButton(request, "Always allow", "always", false));
    }
    answers.append(answerButton(request, "Reject", "reject", false));
    notice.append(answers);

    const hint = document.createElement("div");
    hint.className = "hint";
    if (replying.has(request.id)) {
      hint.textContent = "Sending…";
    } else if (!request.complete) {
      // The user must not permit a command that the panel shows only in part.
      // OpenCode has its own window for the answer. A program that Lacuna starts has none.
      hint.textContent =
        agentKind === "opencode"
          ? "Too long to show in full. Reject it here, or answer in the agent program."
          : "Too long to show in full. It can only be rejected.";
    } else if (request.save.length > 0) {
      hint.textContent = `Always allow: ${request.save.join(", ")}`;
    }
    if (hint.textContent) notice.append(hint);
  }
  return notice;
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

// Changes what shows below the text box. The backend changes the size of the window and
// answers true if the panel grew upward, because there was no room below. The view is then
// above the text box. The changes run one after the other, so that two backend calls cannot
// arrive in the wrong order.
let viewQueue = Promise.resolve();
function setView(next) {
  viewQueue = viewQueue.then(() => applyView(next)).catch(() => {});
  return viewQueue;
}

async function applyView(next) {
  if (next === view) return;
  // An edit of a note does not stay open when the list goes away.
  list.cancelEdit();
  if (next === "list") {
    const data = await invoke("get_data");
    list.setNotes(data.notes);
  }
  // The list of sessions uses the place and the size of the conversation.
  const size = next === "sessions" ? "chat" : next;
  const above = await invoke("set_panel_view", { view: size });
  view = next;
  if (view !== "sessions") stopSessions();
  showView(above);
}

function showView(above) {
  panel.classList.toggle("list-above", view !== "none" && above);
  notesEl.hidden = view !== "list";
  chatEl.hidden = view !== "chat";
  sessionsEl.hidden = view !== "sessions";
  listButton.setAttribute("aria-expanded", String(view === "list"));
  sessionsButton.setAttribute("aria-expanded", String(view === "sessions"));
  renderHead();
}

// Shows the session that the next prompt goes to: its title and its folder. A session can
// be in a different project, so this line is visible with the conversation and with the list.
function renderHead() {
  sessionHead.hidden = view !== "chat" && view !== "sessions";
  if (sessionHead.hidden) return;
  const folder = sessionId ? chat.folder : agentFolder;
  const title = sessionId ? chat.title : "New session";
  // The folder is first: a long title must not push it out of the line.
  sessionHead.textContent = [folder && folderName(folder), title].filter(Boolean).join(" · ");
  sessionHead.title = folder;
}

// A click in the box, below the text or on the model text, goes to the text.
text.parentElement.addEventListener("click", (event) => {
  if (event.target !== text) text.focus();
});

// Shows the model of the session in the corner of the text box. A new session has no model
// yet: the agent program gives it with the session.
function renderModel() {
  const model = agentMode && sessionId ? chat.model || "" : "";
  // The line stays in the agent mode, so that the text box does not change its height.
  modelEl.hidden = !agentMode;
  modelEl.classList.toggle("empty", model === "");
  modelEl.textContent = model;
  modelEl.title = model;
}

function stopSessions() {
  clearInterval(sessionsTimer);
  sessionsTimer = 0;
}

// The user has the pointer or the keyboard focus on the list.
function sessionsInUse() {
  return sessionsEl.matches(":hover") || sessionsEl.contains(document.activeElement);
}

// Shows a text in place of the rows.
function showSessionsText(message) {
  const item = document.createElement("li");
  item.className = "empty";
  item.textContent = message;
  sessionsEl.replaceChildren(item);
}

// `force` renders also when the user has the pointer on the list: the first answer after
// the open must always show.
function renderSessions(force = false) {
  if (!sessionsLoaded) {
    sessionsShown = "";
    showSessionsText("Loading…");
    return;
  }
  const content = JSON.stringify([sessionRows, sessionId, Math.floor(Date.now() / 60000)]);
  if (content === sessionsShown) return;
  // The rows must not move below the pointer: a click would then select a different session.
  // A render also takes the keyboard focus from a row.
  if (!force && sessionsShown && sessionsInUse()) return;
  sessionsShown = content;
  if (sessionRows.length === 0) {
    showSessionsText("No sessions yet.");
    return;
  }
  const now = Date.now();
  sessionsEl.replaceChildren(
    ...sessionRows.map((row) => {
      const item = document.createElement("li");
      const button = document.createElement("button");
      button.type = "button";
      button.className = "session";
      button.classList.toggle("current", row.id === sessionId);
      if (row.id === sessionId) button.setAttribute("aria-current", "true");
      button.classList.toggle("active", row.active);
      button.title = row.folder;

      const title = document.createElement("span");
      title.className = "session-title";
      title.textContent = row.title;

      const detail = document.createElement("span");
      detail.className = "session-detail";
      const age = row.active ? "running" : relativeTime(row.updated, now);
      detail.textContent = [folderName(row.folder), age].filter(Boolean).join(" · ");

      button.append(title, detail);
      button.addEventListener("click", () => selectSession(row));
      item.append(button);
      return item;
    })
  );
}

// Reads the list of the sessions one time. An error stops the reads until the next open.
async function readSessions() {
  if (sessionsBusy) return;
  sessionsBusy = true;
  // The first read can start the program of the agent.
  const slow = agentKind !== "opencode" && !sessionsLoaded;
  if (slow) {
    waitText = "Starting the agent…";
    renderMode();
  }
  try {
    const rows = await invoke("harness_sessions");
    // The user closed the list during the read.
    if (view !== "sessions") return;
    const first = !sessionsLoaded;
    sessionRows = rows;
    sessionsLoaded = true;
    renderSessions(first);
  } catch (error) {
    if (view !== "sessions") return;
    stopSessions();
    // The label has the error. The list must not say "Loading…" or "No sessions yet.".
    if (!sessionsLoaded) sessionsEl.replaceChildren();
    agentError = String(error);
    renderMode();
  } finally {
    sessionsBusy = false;
    if (slow) {
      waitText = "";
      renderMode();
    }
  }
}

// Opens the list of the sessions, or closes it and goes back to the view before.
function toggleSessions() {
  if (sending) return;
  if (view === "sessions") {
    closeSessions();
    return;
  }
  stopPoll();
  // The rows of the last open can be old, so the list starts empty.
  sessionRows = [];
  sessionsLoaded = false;
  // An error of an earlier read is not for this open.
  agentError = "";
  renderMode();
  setView("sessions").then(() => {
    renderSessions();
    readSessions();
    stopSessions();
    sessionsTimer = setInterval(() => {
      if (view === "sessions" && document.hasFocus()) readSessions();
    }, SESSIONS_MS);
  });
  text.focus();
}

function closeSessions() {
  stopSessions();
  // The conversation is read again, because it can be old.
  if (sessionId) showChat();
  else setView("none");
  text.focus();
}

// Makes a session of the list the session of the panel. The next prompt goes to it.
async function selectSession(row) {
  if (sending) return;
  stopPoll();
  stopSessions();
  if (agentKind !== "opencode") {
    // The program loads the session, which needs time. The flag blocks a second click, a
    // send and the plus in that time.
    sending = true;
    waitText = "Loading the session…";
    agentError = "";
    renderMode();
    try {
      await invoke("harness_open", { session: row.id });
    } catch (error) {
      // The session that showed before can be gone in the program also.
      forgetSession(true);
      agentError = String(error);
      keepMode = !document.hasFocus();
      setView("none");
      renderChat();
      return;
    } finally {
      sending = false;
      waitText = "";
      renderMode();
      text.focus();
    }
  }
  sessionId = row.id;
  // The agent of the session is not known until the first read.
  agentId = "";
  agentChanges += 1;
  chat = { ...EMPTY_CHAT, title: row.title, folder: row.folder };
  pendingPrompts = [];
  answered.clear();
  working = false;
  agentError = "";
  chatShown = "";
  showChat();
  renderMode();
  text.focus();
}

// The backend shows the small panel at each open, so the page only sets its own state.
function resetView() {
  list.cancelEdit();
  stopSessions();
  view = "none";
  showView(false);
}

listButton.addEventListener("click", () => {
  setView(view === "list" ? "none" : "list");
  text.focus();
});

// A click in the list must not stop the typing. A text selection stays, so that the user can copy it.
notesEl.addEventListener("mouseup", (event) => {
  if (list.isEditing() || event.target.closest("button, textarea")) return;
  if (window.getSelection().isCollapsed) text.focus();
});

// The same rule for the conversation.
chatEl.addEventListener("mouseup", () => {
  if (window.getSelection().isCollapsed) text.focus();
});

// Puts a text on the clipboard. The second way is for a webview that refuses the first one.
async function copyText(value) {
  try {
    await navigator.clipboard.writeText(value);
    return true;
  } catch {
    const area = document.createElement("textarea");
    area.value = value;
    area.style.position = "fixed";
    area.style.opacity = "0";
    document.body.append(area);
    area.select();
    let done = false;
    try {
      done = document.execCommand("copy");
    } catch {
      // The button shows that the copy failed.
    }
    area.remove();
    text.focus();
    return done;
  }
}

async function copyCode(button) {
  const done = await copyText(button.parentElement.querySelector("code").textContent);
  button.textContent = done ? "Copied" : "Failed";
  setTimeout(() => (button.textContent = "Copy"), COPIED_MS);
}

// A link of an answer opens in the browser. The panel itself never goes to an address.
function openLink(link) {
  invoke("open_link", { url: link.getAttribute("data-href") }).catch((error) => {
    agentError = String(error);
    renderMode();
  });
}

chatEl.addEventListener("click", (event) => {
  const copy = event.target.closest(".copy");
  const link = event.target.closest("a[data-href]");
  if (copy) copyCode(copy);
  else if (link && window.getSelection().isCollapsed) openLink(link);
});

chatEl.addEventListener("keydown", (event) => {
  const link = event.target.closest("a[data-href]");
  if (link && event.key === "Enter") {
    event.preventDefault();
    openLink(link);
  }
});

// An edit or a delete in the list changes the notes. Read them again while the list is open.
listen("data-changed", async () => {
  if (view !== "list") return;
  const data = await invoke("get_data");
  if (view === "list") list.setNotes(data.notes);
});

// Shows the conversation: the messages, the prompts that are on their way, and a status line.
// The element of one message. Only an answer of the agent has Markdown: a prompt shows as
// the user wrote it.
function messageElement(message) {
  const item = document.createElement("div");
  item.className = `message ${message.role}`;
  if (message.role === "assistant") item.append(...markdownElements(message.text, document));
  else item.textContent = message.text;
  return item;
}

function renderChat(toBottom = false) {
  // Stay at the bottom only if the user is there, so that older text can be read during an update.
  const atBottom = chatEl.scrollHeight - chatEl.scrollTop - chatEl.clientHeight < 8;
  const shown = [...chat.messages, ...pendingPrompts];
  // Without a change, the elements stay, so that a text selection of the user stays also.
  const open = openRequests();
  const requests = open.map((request) => request.id);
  // A new permission request must be seen, so the view goes to it.
  const newRequest = requests.some((id) => !noticed.includes(id));
  if (newRequest) toBottom = true;
  // When the requests change, the buttons can be at a new place. They are locked for a moment.
  if (requests.length > 0 && requests.join() !== noticed.join()) {
    lockedUntil = Date.now() + BUTTON_LOCK_MS;
    clearTimeout(lockTimer);
    lockTimer = setTimeout(() => renderChat(), BUTTON_LOCK_MS + 20);
  }
  noticed = requests;
  const content = JSON.stringify([
    shown,
    working,
    chat.activity,
    open,
    [...replying],
    buttonsLocked(),
  ]);
  if (content === chatShown) {
    if (toBottom) scrollChat(newRequest);
    return;
  }
  chatShown = content;
  // A message with no change stays where it is in the page: its text selection and the
  // scroll of its code blocks stay, and the answer is not parsed again.
  const used = new Set();
  const items = shown.map((message) => {
    const key = JSON.stringify([message.role, message.text]);
    const old = messageItems.get(message.id);
    if (old && old.key === key && !used.has(old.element)) {
      used.add(old.element);
      return old.element;
    }
    const element = messageElement(message);
    used.add(element);
    messageItems.set(message.id, { key, element });
    return element;
  });
  for (const id of [...messageItems.keys()]) {
    if (!used.has(messageItems.get(id).element)) messageItems.delete(id);
  }
  // The status and the permission requests are made again below.
  for (const child of [...chatEl.children]) {
    if (!used.has(child)) child.remove();
  }
  items.forEach((item, index) => {
    if (chatEl.children[index] !== item) chatEl.insertBefore(item, chatEl.children[index] || null);
  });
  if (waiting()) {
    chatEl.append(permissionNotice());
  } else if (working) {
    const status = document.createElement("div");
    status.className = "chat-status";
    status.textContent = chat.activity ? `Working… (${chat.activity})` : "Working…";
    chatEl.append(status);
  }
  if (toBottom || atBottom) scrollChat(newRequest);
}

// Moves the view to the end of the conversation. For a new permission request that is taller
// than the view, it moves to the start of the request: the user must see the first command
// before the answer buttons, which are at the end.
function scrollChat(newRequest) {
  const notice = chatEl.querySelector(".chat-notice");
  if (newRequest && notice && notice.offsetHeight > chatEl.clientHeight) {
    const top = notice.getBoundingClientRect().top - chatEl.getBoundingClientRect().top;
    chatEl.scrollTop += top;
  } else {
    chatEl.scrollTop = chatEl.scrollHeight;
  }
}

function stopPoll() {
  clearInterval(pollTimer);
  pollTimer = 0;
}

// Reads the conversation one time.
async function pollOnce() {
  if (pollBusy || !sessionId) return;
  pollBusy = true;
  const session = sessionId;
  const changes = agentChanges;
  try {
    const next = await invoke("harness_conversation", { session });
    // The user started a new session or left the conversation during the call.
    if (session !== sessionId) return;
    // The agent follows the session, but not from a read that is older than a change.
    if (changes === agentChanges && !agentBusy) agentId = next.agent;
    // A subagent worked or a request waited at the last read.
    const busyBefore = chat.subagents || chat.permissions.length > 0;
    chat = next;
    // An answered request that OpenCode took out of its list can be forgotten.
    for (const id of answered) {
      if (!next.permissions.some((request) => request.id === id)) answered.delete(id);
    }
    pendingPrompts = pendingPrompts.filter(
      (prompt) => !next.messages.some((message) => message.id === prompt.id)
    );
    // After a send, the agent can need a moment to start. The turn is complete when the agent
    // does not work and a new "stopped" item is there.
    const started = next.idle !== idleAtSend;
    const late = Date.now() - sentAt > START_LIMIT_MS;
    if (next.status === "working") ranSinceSend = true;
    // The turn is not complete while a subagent works or a permission request waits. A
    // subagent can ask for a permission after the agent of the session stopped.
    working =
      next.status === "working" ||
      next.subagents ||
      next.permissions.length > 0 ||
      // One read with no work is not the end: after an answer to a request, or between a
      // subagent and the agent of the session, a read can see nothing for a moment.
      busyBefore ||
      (!started && !late);
    // A new "stopped" item means that OpenCode has all prompts of this turn.
    if (started) pendingPrompts = [];
    if (!working) {
      stopPoll();
      // An error that shows already, for example of a send, stays.
      if (agentError) {
        // Keep it.
      } else if (next.status === "failed") {
        agentError = next.error;
      } else if (!started && sentAt && !ranSinceSend) {
        agentError = "The agent did not start.";
      }
    }
    renderChat();
    renderMode();
  } catch (error) {
    if (session !== sessionId) return;
    working = false;
    agentError = String(error);
    stopPoll();
    renderChat();
    renderMode();
  } finally {
    pollBusy = false;
  }
}

// Reads the conversation now, and then each second while the panel shows it.
function startPoll() {
  stopPoll();
  pollOnce();
  pollTimer = setInterval(() => {
    if (agentMode && view === "chat" && document.hasFocus()) pollOnce();
  }, POLL_MS);
}

// Shows the conversation of the session again, for example after the panel opens.
function showChat() {
  if (!sessionId) return;
  // No send is in progress here, so the status from OpenCode decides.
  idleAtSend = "";
  sentAt = 0;
  ranSinceSend = false;
  setView("chat").then(() => {
    // A request that shows again is new for the user, so the buttons are locked again.
    noticed = [];
    renderChat(true);
  });
  startPoll();
}

// Forgets the session. The next prompt makes a new session.
// Takes the session out of the panel. With `close`, the program of the agent is told. A
// program that Lacuna starts then stops the work of the session: its connection has one
// session, so a turn that continues could not be seen or answered.
function forgetSession(close) {
  stopPoll();
  if (close && sessionId) {
    // The agents are not read before the program has closed the session: the read would
    // find a session that still works.
    closing += 1;
    invoke("harness_close", { session: sessionId })
      .catch(() => {})
      .then(() => {
        closing -= 1;
        renderMode();
      });
  }
  sessionId = null;
  chat = EMPTY_CHAT;
  pendingPrompts = [];
  answered.clear();
  working = false;
}

function newSession() {
  if (sending) return;
  forgetSession(true);
  agentError = "";
  setView("none");
  renderChat();
  renderMode();
  text.focus();
}

function renderMode() {
  modeButton.hidden = !agentEnabled;
  // A mark on the button shows that a conversation waits behind it.
  modeButton.classList.toggle("has-session", sessionId !== null && !agentMode);
  if (agentMode) modeButton.title = "Back to the note (Ctrl+O)";
  else modeButton.title = sessionId ? "Show the conversation (Ctrl+O)" : MODE_TITLE;
  modeButton.setAttribute("aria-label", modeButton.title);
  panel.classList.toggle("agent", agentMode);
  colorsEl.hidden = agentMode;
  listButton.hidden = agentMode;

  modeLabel.hidden = !agentMode;
  // The order: an error, then a send in progress, then a permission request.
  const attention = !agentError && !sending && waiting();
  if (agentError) modeLabel.textContent = agentError;
  else if (waitText) modeLabel.textContent = waitText;
  else if (sending) modeLabel.textContent = starting ? "Starting the agent…" : "Sending…";
  else modeLabel.textContent = attention ? "Permission required" : agentName();
  modeLabel.title = agentError;
  modeLabel.classList.toggle("failed", agentError !== "");
  modeLabel.classList.toggle("attention", attention);

  newButton.hidden = !agentMode || sessionId === null;
  newButton.disabled = sending;
  sessionsButton.hidden = !agentMode || !features.sessions;
  sessionsButton.disabled = sending;
  agentsButton.hidden = !agentMode || !features.agents;
  // The avatars are for the agent mode only, and for a program that has agents.
  if (!agentMode || !features.agents) avatarsOpen = false;
  agentsButton.setAttribute("aria-expanded", String(avatarsOpen));
  syncAvatars();
  renderHead();
  renderModel();

  // The button shows the word "Save" in the note mode and a send icon in the agent mode.
  save.title = agentMode ? "Send (Enter)" : "Enter";
  if (agentMode) save.setAttribute("aria-label", "Send (Enter)");
  else save.removeAttribute("aria-label");
  save.disabled = sending;
  text.placeholder = agentMode ? "Ask the agent…" : "Write a note…";
}

// The name of the agent for the bar. The default agent has the general word.
function agentName() {
  if (!agentId) return "Agent";
  const agent = (agents || []).find((item) => item.id === agentId);
  return agent ? agent.name : agentId;
}

// The agent cannot change now: OpenCode would use the new agent in the middle of a turn.
function agentLocked() {
  return sending || working || waiting() || agentBusy;
}

// Reads the agents for the session that shows.
async function readAgents() {
  const session = sessionId;
  // A program that Lacuna starts gives its agents only after the start.
  const slow = agentKind !== "opencode" && agents === null;
  if (slow) {
    waitText = "Starting the agent…";
    renderMode();
  }
  try {
    const list = await invoke("harness_agents", { session });
    if (session !== agentsFor) return;
    agents = list;
    if (avatarsOpen && list.length === 0) {
      avatarsOpen = false;
      agentError = "There are no agents for this folder.";
    }
  } catch (error) {
    if (session !== agentsFor) return;
    agents = null;
    avatarsOpen = false;
    agentError = String(error);
  } finally {
    if (slow) waitText = "";
    // Also after a read that is not used any more: the bar must lose the wait text.
    renderMode();
  }
}

// Gives the column of avatars what it must show. Each render of the bar calls this function.
function syncAvatars() {
  // Not during a send or a load: the session id changes at its end, and a read with the
  // old id would be for a session that the panel does not have any more.
  if (avatarsOpen && !sending && closing === 0 && agentsFor !== sessionId) {
    // The list can be for a different folder. The old list shows until the new one is
    // there, and the backend refuses an agent that the session cannot have.
    agentsFor = sessionId;
    readAgents();
  }
  const view =
    avatarsOpen && agents
      ? // A session with no agent has the default agent of the program.
        { agents, current: agentId || features.default_agent, locked: agentLocked() }
      : null;
  const next = JSON.stringify(view);
  if (next === avatarsSent) return;
  avatarsSent = next;
  invoke("set_avatars", { view }).catch(() => {});
}

// The user selected an agent in the column of avatars.
async function pickAgent(id) {
  if (!avatarsOpen || agentLocked() || !(agents || []).some((agent) => agent.id === id)) return;
  agentChanges += 1;
  agentError = "";
  const session = sessionId;
  if (session === null) {
    // The next new session starts with this agent.
    agentId = id;
    renderMode();
    return;
  }
  agentBusy = true;
  renderMode();
  try {
    await invoke("harness_set_agent", { session, agent: id });
    if (session === sessionId) agentId = id;
  } catch (error) {
    if (session === sessionId) agentError = String(error);
  } finally {
    agentBusy = false;
    agentChanges += 1;
    renderMode();
  }
}

// Changes between the note mode and the agent mode. The text stays.
function setAgentMode(on) {
  if (sending || on === agentMode || (on && !agentEnabled)) return;
  agentMode = on;
  agentError = "";
  if (on && sessionId) {
    showChat();
  } else {
    stopPoll();
    setView("none");
  }
  renderMode();
  text.focus();
}

async function load() {
  resetView();
  // The backend hid the column of avatars with the panel.
  avatarsOpen = false;
  avatarsSent = "null";
  // A call that ended after the panel opened can have opened the column again.
  invoke("set_avatars", { view: null }).catch(() => {});
  stopPoll();
  // Each open starts in the note mode, so that a note cannot go to an agent by accident.
  // A send that is in progress, or that failed while the panel was hidden, stays visible.
  // An error of the agent or of the poll does not keep the mode: it shows again with the
  // conversation.
  if (!sending && !keepMode) {
    agentMode = false;
    agentError = "";
  }
  keepMode = false;
  renderMode();
  const data = await invoke("get_data");
  color = data.color || COLORS[0];
  agentEnabled = data.opencode.enabled;
  agentFolder = data.opencode.folder;
  const kind = data.opencode.kind || "opencode";
  if (kind !== agentKind && !sending) {
    // The session is of the program that was selected before. It cannot continue here.
    agentKind = kind;
    features = ALL_FEATURES;
    // The backend stopped the old program when the setting changed.
    forgetSession(false);
    agentId = "";
  }
  if (agentEnabled) {
    // The last value stays until the new one is there. After a failure, all controls show.
    invoke("harness_features")
      .then((next) => (features = next))
      .catch(() => (features = ALL_FEATURES))
      .then(renderMode);
  }
  if (!agentEnabled && !sending) {
    // With the feature off, the session and its conversation are forgotten.
    agentMode = false;
    agentError = "";
    forgetSession(false);
    agentId = "";
  }
  renderColors();
  renderMode();
  if (agentMode && sessionId) showChat();
  text.focus();
}

// Sends the text to the session of OpenCode, or to a new session, and shows the conversation.
async function sendPrompt() {
  const sent = text.value;
  if (sending || !sent.trim()) return;
  sending = true;
  starting = agentKind !== "opencode" && sessionId === null;
  agentError = "";
  renderMode();
  try {
    const fresh = sessionId === null;
    const result = await invoke("harness_send", {
      text: sent,
      session: sessionId,
      // A new session starts with the agent that the user selected.
      agent: fresh && agentId ? agentId : null,
    });
    sessionId = result.session;
    // The prompt shows at once. OpenCode puts it into the conversation some time later.
    pendingPrompts.push({ id: result.message, role: "user", text: sent.trim() });
    idleAtSend = chat.idle;
    sentAt = Date.now();
    ranSinceSend = false;
    working = true;
    // A new session has no title and no folder until the first read. The line below the bar
    // must not be empty in that time.
    if (fresh) chat = { ...chat, folder: agentFolder, title: "New session" };
    // If the user changed the text during the send, the new text stays.
    if (text.value === sent) text.value = "";
    await setView("chat");
    renderChat(true);
    startPoll();
  } catch (error) {
    agentError = String(error);
    keepMode = !document.hasFocus();
  } finally {
    sending = false;
    starting = false;
    renderMode();
    text.focus();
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
newButton.addEventListener("click", newSession);
sessionsButton.addEventListener("click", toggleSessions);
agentsButton.addEventListener("click", () => {
  avatarsOpen = !avatarsOpen;
  // Each open reads the agents again: the user can add one in OpenCode.
  agentsFor = undefined;
  renderMode();
  text.focus();
});
listen("agent-picked", (event) => pickAgent(String(event.payload)));

// A click in the list of sessions must not stop the typing.
sessionsEl.addEventListener("mouseup", (event) => {
  if (!event.target.closest("button")) text.focus();
});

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
    if (!event.repeat && !(view === "list" && list.isEditing())) setAgentMode(!agentMode);
    return;
  }
  if (event.key === "Escape") {
    // A key that is held must not close the list and then discard the text.
    if (event.repeat) return;
    // During a send, the text must stay until the answer comes.
    if (sending) return;
    // From inside to outside: an open edit, then the list, then the panel.
    if (view === "list" && list.isEditing()) {
      list.cancelEdit();
      text.focus();
      return;
    }
    if (view === "list") {
      setView("none");
      text.focus();
      return;
    }
    if (view === "sessions") {
      closeSessions();
      return;
    }
    // The session stays, so that the conversation shows again at the next open.
    text.value = "";
    agentError = "";
    stopPoll();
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
