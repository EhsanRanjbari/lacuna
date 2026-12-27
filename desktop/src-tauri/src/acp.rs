// The connection to a harness that speaks the Agent Client Protocol (ACP): JSON-RPC 2.0, one
// JSON object for each line, on the standard input and output of a process. Lacuna starts the
// process in WSL and keeps it until the program ends, the function is switched off, or the
// user selects a different harness. The first harness is Claude Code, through its adapter.
//
// The module has two parts. The first part is the state of the session, which changes only
// through functions with no input and output, so that tests can run it with recorded messages.
// The second part is the process and its threads.

use std::{
    collections::HashMap,
    io::{BufRead, BufReader, Read, Write},
    os::windows::process::CommandExt,
    process::{Child, ChildStdin, Command, Stdio},
    sync::{mpsc, Arc, Mutex},
    thread,
    time::Duration,
};

use serde_json::{json, Value};

use crate::harness::{Agent, Conversation, Message, Permission, Sent, SessionRow};
use crate::opencode::{is_agent_id, Settings, AGENT_COUNT, DESCRIPTION_LIMIT};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
// The adapter that makes Claude Code speak ACP. The version is fixed: the messages in the
// tests of this module were recorded with it. RELEASING.md says when to look for a new one.
const CLAUDE_CODE_COMMAND: &str = "exec npx -y @agentclientprotocol/claude-agent-acp@0.117.1";
// The first start downloads the adapter.
const START_LIMIT: Duration = Duration::from_secs(90);
const SESSION_LIMIT: Duration = Duration::from_secs(30);
// A load sends the full conversation again.
const LOAD_LIMIT: Duration = Duration::from_secs(60);
// The agent of a session for which the user selected none.
pub const DEFAULT_AGENT: &str = "default";
const SESSION_COUNT: usize = 30;

const START_FAILED: &str =
    "Claude Code did not start. It needs node 22 or newer and npx in the WSL shell.";
const STOPPED: &str = "The agent program stopped.";
const STOPPED_SESSION: &str = "The agent program stopped. Push +.";
const SESSION_GONE: &str = "The session is gone. Push +.";
const BUSY: &str = "The agent works. Wait for the answer.";
const NO_ANSWER: &str = "The agent program did not answer.";
const NO_SUCH_AGENT: &str = "The agent program does not have this agent.";
const REQUEST_GONE: &str = "The request is not there any more.";
const UNREADABLE: &str = "The answer of the agent program cannot be read.";

// The limits of what the memory keeps and of what the page gets.
const MESSAGE_COUNT: usize = 200;
const MESSAGE_LIMIT: usize = 100_000;
const ERROR_LIMIT: usize = 200;
const NAME_LIMIT: usize = 60;
const TITLE_LIMIT: usize = 80;
const FOLDER_LIMIT: usize = 200;
const ID_LIMIT: usize = 100;
const LINE_SIZE_LIMIT: usize = 4_000_000;
// A permission request that is larger than this cannot be permitted from the panel, because
// the user does not see all of it. One text can use the full size: the panel is the only
// place where the user can answer, and a real shell command can be long.
const RESOURCE_COUNT: usize = 20;
const TOTAL_LIMIT: usize = 1500;
const LINE_LIMIT: usize = 20;
// The maximum numbers of what waits or runs at one time, and of the answers of a request.
const PENDING_COUNT: usize = 20;
const TOOL_COUNT: usize = 50;
const CHOICE_COUNT: usize = 10;

fn cut(text: &str, limit: usize) -> String {
    text.chars().take(limit).collect()
}

// One answer option of a permission request.
#[derive(Clone, Debug, PartialEq)]
struct Choice {
    id: String,
    // "allow_once", "allow_always", "reject_once" or "reject_always".
    kind: String,
}

// A permission request of the agent that waits for the answer of the user.
#[derive(Clone, Debug, PartialEq)]
struct Pending {
    // The id of the JSON-RPC request of the agent. The answer must have the same id.
    rpc_id: Value,
    permission: Permission,
    choices: Vec<Choice>,
}

// The session that the panel shows. The memory has only this one. A different session comes
// from the agent program again, with a load.
#[derive(Debug, Default, PartialEq)]
struct Session {
    id: String,
    folder: String,
    title: String,
    messages: Vec<Message>,
    // A prompt was sent, and its answer did not arrive yet.
    working: bool,
    // The JSON-RPC id of the prompt that runs.
    prompt: Option<u64>,
    // The number of turns that ended. The page sees it as the id of the newest stop.
    turns: u64,
    error: String,
    // The tools that run now: the id of the call and its name for the page.
    tools: Vec<(String, String)>,
    permissions: Vec<Pending>,
    // The process of this session ended. The session shows, but cannot get a prompt.
    stopped: bool,
    // The agents that the session can have, and the id of the one that it has.
    agents: Vec<Agent>,
    agent: String,
    // The name of the model of the session. Empty if the agent program did not give it.
    model: String,
    // The session was made to read the agents, and no prompt went to it. The panel does not
    // know its id: the first prompt of a new session uses it.
    draft: bool,
    // The agent program sends the old conversation of the session now.
    loading: bool,
}

type Answer = Result<Value, String>;

#[derive(Default)]
struct State {
    session: Option<Session>,
    // The calls of Lacuna that wait for the answer of the agent program.
    waiting: HashMap<u64, mpsc::Sender<Answer>>,
    next_call: u64,
    next_item: u64,
    // The number of the process whose messages are valid. 0: there is no process.
    process: u64,
    // The sessions of the last list: the id, with the folder and the title. A load takes
    // only an id and a folder that the agent program gave.
    listed: HashMap<String, (String, String)>,
}

impl State {
    fn item(&mut self, prefix: &str) -> String {
        self.next_item += 1;
        format!("{prefix}-{}", self.next_item)
    }

    fn call_id(&mut self) -> u64 {
        self.next_call += 1;
        self.next_call
    }
}

fn error_message(error: &Value) -> String {
    match error["message"].as_str().map(str::trim) {
        Some(text) if !text.is_empty() => cut(text, ERROR_LIMIT),
        _ => UNREADABLE.to_string(),
    }
}

// Puts a text part at the end of the conversation.
fn add_chunk(session: &mut Session, role: &'static str, id: &str, text: &str) {
    let same = session
        .messages
        .last()
        .is_some_and(|last| last.role == role && last.id == id);
    if !same {
        session.messages.push(Message {
            id: id.to_string(),
            role,
            text: String::new(),
        });
        if session.messages.len() > MESSAGE_COUNT {
            session.messages.remove(0);
        }
    }
    let last = session.messages.last_mut().expect("a message was added");
    let room = MESSAGE_LIMIT.saturating_sub(last.text.chars().count());
    last.text.extend(text.chars().take(room));
}

// The agents of a session, and the id of the one that it has. The agent program gives them
// as the option "agent" of the session. None: the session has no such option.
fn read_agents(options: &Value) -> Option<(Vec<Agent>, String)> {
    let option = options
        .as_array()?
        .iter()
        .find(|option| option["id"] == "agent")?;
    let agents = option["options"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|item| {
            let id = item["value"].as_str().filter(|id| is_agent_id(id))?;
            let name = item["name"].as_str().map(str::trim).unwrap_or_default();
            Some(Agent {
                id: id.to_string(),
                name: cut(if name.is_empty() { id } else { name }, NAME_LIMIT),
                description: cut(
                    item["description"].as_str().unwrap_or_default().trim(),
                    DESCRIPTION_LIMIT,
                ),
            })
        })
        .take(AGENT_COUNT)
        .collect();
    let current = option["currentValue"]
        .as_str()
        .filter(|id| is_agent_id(id))
        .unwrap_or(DEFAULT_AGENT);
    Some((agents, current.to_string()))
}

// The name of the model of a session, from its option "model". None: no such option.
fn read_model(options: &Value) -> Option<String> {
    let option = options
        .as_array()?
        .iter()
        .find(|option| option["id"] == "model")?;
    let current = option["currentValue"].as_str()?;
    let name = option["options"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|item| item["value"] == current)
        .and_then(|item| item["name"].as_str())
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .unwrap_or(current);
    Some(cut(name, TITLE_LIMIT))
}

// Takes the agents and the model from the options of a session. An option that is not in
// the list keeps its old values.
fn apply_options(session: &mut Session, options: &Value) {
    if let Some((agents, agent)) = read_agents(options) {
        session.agents = agents;
        session.agent = agent;
    }
    if let Some(model) = read_model(options) {
        session.model = model;
    }
}

// The time "2026-12-24T13:02:32.463Z" in milliseconds since 1970. 0 if it cannot be read.
fn parse_time(text: &str) -> u64 {
    let number = |range: std::ops::Range<usize>| -> Option<u64> {
        let part = text.get(range)?;
        if part.bytes().all(|b| b.is_ascii_digit()) {
            part.parse().ok()
        } else {
            None
        }
    };
    let read = || -> Option<u64> {
        let bytes = text.as_bytes();
        if bytes.len() < 20 || bytes[4] != b'-' || bytes[7] != b'-' || bytes[10] != b'T' {
            return None;
        }
        if bytes[13] != b':' || bytes[16] != b':' || !text.ends_with('Z') {
            return None;
        }
        let (year, month, day) = (number(0..4)?, number(5..7)?, number(8..10)?);
        let (hour, minute, second) = (number(11..13)?, number(14..16)?, number(17..19)?);
        if year < 1970 || !(1..=12).contains(&month) || !(1..=31).contains(&day) {
            return None;
        }
        if hour > 23 || minute > 59 || second > 60 {
            return None;
        }
        let millis = match bytes[19] {
            b'Z' => 0,
            b'.' => {
                let digits = &text[20..text.len() - 1];
                if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
                    return None;
                }
                format!("{digits:0<3}")[..3].parse().ok()?
            }
            _ => return None,
        };
        // The days from 1970 to the date, for the calendar of today.
        let shifted = if month <= 2 { year - 1 } else { year };
        let era = shifted / 400;
        let year_of_era = shifted - era * 400;
        let day_of_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
        let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
        let days = era * 146_097 + day_of_era - 719_468;
        Some((((days * 24 + hour) * 60 + minute) * 60 + second) * 1000 + millis)
    };
    read().unwrap_or(0)
}

// Makes the rows of the list of sessions from the answer of the agent program: the newest
// ones first. Keeps the folder and the title of each row for a later load.
fn map_sessions(state: &mut State, sessions: &Value) -> Vec<SessionRow> {
    let current = state
        .session
        .as_ref()
        .filter(|session| session.working)
        .map(|session| session.id.clone());
    let mut rows: Vec<(SessionRow, String)> = sessions
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|item| {
            let id = item["sessionId"]
                .as_str()
                .filter(|id| !id.is_empty() && id.len() <= ID_LIMIT)?;
            let folder = item["cwd"]
                .as_str()
                .filter(|folder| folder.starts_with('/'))?;
            let title = match item["title"].as_str().map(str::trim) {
                Some(title) if !title.is_empty() => cut(title, TITLE_LIMIT),
                _ => "Untitled".to_string(),
            };
            Some((
                SessionRow {
                    id: id.to_string(),
                    title,
                    folder: cut(folder, FOLDER_LIMIT),
                    updated: parse_time(item["updatedAt"].as_str().unwrap_or_default()),
                    active: current.as_deref() == Some(id),
                },
                folder.to_string(),
            ))
        })
        .collect();
    rows.sort_by_key(|row| std::cmp::Reverse(row.0.updated));
    rows.truncate(SESSION_COUNT);
    state.listed = rows
        .iter()
        .map(|(row, folder)| (row.id.clone(), (folder.clone(), row.title.clone())))
        .collect();
    rows.into_iter().map(|(row, _)| row).collect()
}

// Applies one `session/update` notification of the agent.
fn apply_update(state: &mut State, update: &Value) {
    let kind = update["sessionUpdate"].as_str().unwrap_or_default();
    match kind {
        "agent_message_chunk" => {
            let Some(text) = update["content"]["text"].as_str() else {
                return;
            };
            let id = match update["messageId"].as_str() {
                Some(id) if !id.is_empty() => cut(id, ID_LIMIT),
                // Without an id, the text continues the answer that shows last.
                _ => match state.session.as_ref().and_then(|s| s.messages.last()) {
                    Some(last) if last.role == "assistant" => last.id.clone(),
                    _ => state.item("a"),
                },
            };
            if let Some(session) = state.session.as_mut() {
                add_chunk(session, "assistant", &id, text);
            }
        }
        // The agent program sends the old prompts of a session that loads. In a turn, the
        // prompt is in the conversation already.
        "user_message_chunk" => {
            let Some(text) = update["content"]["text"].as_str() else {
                return;
            };
            let id = match update["messageId"].as_str() {
                Some(id) if !id.is_empty() => cut(id, ID_LIMIT),
                _ => state.item("u"),
            };
            if let Some(session) = state.session.as_mut().filter(|session| session.loading) {
                add_chunk(session, "user", &id, text);
            }
        }
        "config_option_update" => {
            if let Some(session) = state.session.as_mut() {
                apply_options(session, &update["configOptions"]);
            }
        }
        "tool_call" | "tool_call_update" => {
            let Some(session) = state.session.as_mut() else {
                return;
            };
            let Some(id) = update["toolCallId"].as_str() else {
                return;
            };
            // The list has the cut id, so the compare must use it also.
            let id = cut(id, ID_LIMIT);
            let id = id.as_str();
            let ended = matches!(update["status"].as_str(), Some("completed" | "failed"));
            // An update often has only the fields that changed, so the name can be missing.
            let before = session
                .tools
                .iter()
                .find(|(tool, _)| tool == id)
                .map(|(_, name)| name.clone());
            session.tools.retain(|(tool, _)| tool != id);
            if !ended {
                let name = update["kind"]
                    .as_str()
                    .map(|kind| cut(kind, NAME_LIMIT))
                    .or(before)
                    .unwrap_or_else(|| "tool".to_string());
                session.tools.push((id.to_string(), name));
                if session.tools.len() > TOOL_COUNT {
                    session.tools.remove(0);
                }
            }
        }
        "session_info_update" => {
            if let (Some(session), Some(title)) = (state.session.as_mut(), update["title"].as_str())
            {
                session.title = cut(title.trim(), TITLE_LIMIT);
            }
        }
        _ => {}
    }
}

// The texts of a permission request. For a shell command, the command says all. For each
// other tool, the title and the paths show also: a field "command" can be one word there.
fn request_resources(tool: &Value) -> Vec<String> {
    let command = tool["rawInput"]["command"].as_str();
    if let (Some(command), Some("execute")) = (command, tool["kind"].as_str()) {
        return vec![command.to_string()];
    }
    let mut resources = Vec::new();
    if let Some(title) = tool["title"].as_str().filter(|title| !title.is_empty()) {
        resources.push(title.to_string());
    }
    for location in tool["locations"].as_array().into_iter().flatten() {
        if let Some(path) = location["path"].as_str() {
            if !resources.iter().any(|text| text == path) {
                resources.push(path.to_string());
            }
        }
    }
    if let Some(command) = command {
        if !resources.iter().any(|text| text == command) {
            resources.push(command.to_string());
        }
    }
    resources
}

// Makes the small form of a `session/request_permission` request for the page.
fn map_permission(rpc_id: &Value, params: &Value, id: String) -> Pending {
    let tool = &params["toolCall"];
    let choices: Vec<Choice> = params["options"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|option| {
            Some(Choice {
                // The answer must have the full id, so a long id is not usable.
                id: option["optionId"]
                    .as_str()
                    .filter(|id| id.len() <= ID_LIMIT)?
                    .to_string(),
                kind: cut(option["kind"].as_str()?, NAME_LIMIT),
            })
        })
        .take(CHOICE_COUNT)
        .collect();
    // The name of the "always" option says what the agent program will permit later.
    let always = params["options"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|option| option["kind"] == "allow_always")
        .map(|option| option["name"].as_str().unwrap_or_default().to_string());
    let resources = request_resources(tool);
    let too_long = |text: &String| text.chars().count() > TOTAL_LIMIT;
    let characters: usize = resources.iter().map(|text| text.chars().count()).sum();
    let lines = resources.len()
        + resources
            .iter()
            .map(|text| text.matches('\n').count())
            .sum::<usize>();
    let complete = !resources.is_empty()
        && resources.len() <= RESOURCE_COUNT
        && !always.iter().any(too_long)
        && characters <= TOTAL_LIMIT
        && lines <= LINE_LIMIT
        && choices.iter().any(|choice| choice.kind == "allow_once");
    Pending {
        rpc_id: rpc_id.clone(),
        permission: Permission {
            id,
            action: cut(tool["kind"].as_str().unwrap_or("tool"), NAME_LIMIT),
            resources: resources
                .iter()
                .take(RESOURCE_COUNT)
                .map(|text| cut(text, TOTAL_LIMIT))
                .collect(),
            more: resources.len().saturating_sub(RESOURCE_COUNT),
            agent: String::new(),
            save: always
                .iter()
                .filter(|name| !name.is_empty())
                .map(|name| cut(name, TOTAL_LIMIT))
                .collect(),
            complete,
            always: always.is_some(),
        },
        choices,
    }
}

// The option of the request for the decision of the user: "once", "always" or "reject".
fn pick_choice<'a>(choices: &'a [Choice], decision: &str) -> Option<&'a str> {
    let kinds: &[&str] = match decision {
        "once" => &["allow_once"],
        "always" => &["allow_always"],
        "reject" => &["reject_once", "reject_always"],
        _ => &[],
    };
    kinds.iter().find_map(|kind| {
        choices
            .iter()
            .find(|choice| choice.kind == *kind)
            .map(|choice| choice.id.as_str())
    })
}

fn answer_message(rpc_id: &Value, option: Option<&str>) -> Value {
    let outcome = match option {
        Some(id) => json!({ "outcome": "selected", "optionId": id }),
        None => json!({ "outcome": "cancelled" }),
    };
    json!({ "jsonrpc": "2.0", "id": rpc_id, "result": { "outcome": outcome } })
}

// The end of the turn: the answer of the agent to the prompt request.
fn end_turn(session: &mut Session, error: Option<String>) {
    session.working = false;
    session.prompt = None;
    session.turns += 1;
    session.tools.clear();
    session.permissions.clear();
    session.error = error.unwrap_or_default();
}

// Handles one line of the agent program. Returns the messages that Lacuna must write back.
fn handle_line(state: &mut State, line: &str) -> Vec<Value> {
    // An interactive shell can print text that is not a message.
    let Ok(message) = serde_json::from_str::<Value>(line) else {
        return Vec::new();
    };
    let method = message["method"].as_str();
    // An id is a number or a short text. The answer to a request repeats it.
    let id = message.get("id").filter(|id| match id {
        Value::Number(_) => true,
        Value::String(text) => text.len() <= ID_LIMIT,
        _ => false,
    });
    let ours = |state: &State, params: &Value| {
        state
            .session
            .as_ref()
            .is_some_and(|session| params["sessionId"].as_str() == Some(session.id.as_str()))
    };
    match (method, id) {
        // A request of the agent program.
        (Some("session/request_permission"), Some(id)) => {
            let params = &message["params"];
            let full = state
                .session
                .as_ref()
                .is_some_and(|session| session.permissions.len() >= PENDING_COUNT);
            if !ours(state, params) || full {
                return vec![answer_message(id, None)];
            }
            let item = state.item("perm");
            let pending = map_permission(id, params, item);
            if let Some(session) = state.session.as_mut() {
                session.permissions.push(pending);
            }
            Vec::new()
        }
        (Some(_), Some(id)) => vec![json!({
            "jsonrpc": "2.0",
            "id": id,
            "error": { "code": -32601, "message": "Method not found" }
        })],
        // A notification.
        (Some("session/update"), None) => {
            let params = &message["params"];
            if ours(state, params) {
                apply_update(state, &params["update"]);
            }
            Vec::new()
        }
        (Some(_), None) => Vec::new(),
        // An answer to a call of Lacuna.
        (None, Some(id)) => {
            let Some(id) = id.as_u64() else {
                return Vec::new();
            };
            let error = message.get("error").filter(|error| !error.is_null());
            if let Some(session) = state
                .session
                .as_mut()
                .filter(|session| session.prompt == Some(id))
            {
                end_turn(session, error.map(error_message));
            } else if let Some(waiter) = state.waiting.remove(&id) {
                let _ = waiter.send(match error {
                    Some(error) => Err(error_message(error)),
                    None => Ok(message["result"].clone()),
                });
            }
            Vec::new()
        }
        (None, None) => Vec::new(),
    }
}

// The agent program ended: nothing can arrive any more.
fn process_ended(state: &mut State) {
    state.process = 0;
    // A dropped sender ends the wait of its call at once.
    state.waiting.clear();
    if let Some(session) = state.session.as_mut() {
        if !session.stopped {
            session.stopped = true;
            end_turn(session, Some(STOPPED.to_string()));
        }
    }
}

// Takes the session out of the state. Returns the messages that end its work in the agent
// program: the memory has one session, so a turn that continues could not be seen, and its
// permission requests could not be answered.
fn drop_session(state: &mut State) -> Vec<Value> {
    let Some(session) = state.session.take() else {
        return Vec::new();
    };
    if session.stopped {
        return Vec::new();
    }
    let mut messages: Vec<Value> = session
        .permissions
        .iter()
        .map(|pending| answer_message(&pending.rpc_id, None))
        .collect();
    if session.working {
        messages.push(json!({
            "jsonrpc": "2.0",
            "method": "session/cancel",
            "params": { "sessionId": session.id }
        }));
    }
    messages
}

fn snapshot(session: &Session) -> Conversation {
    Conversation {
        messages: session.messages.clone(),
        status: if session.working || session.loading {
            "working"
        } else if session.error.is_empty() {
            "done"
        } else {
            "failed"
        },
        activity: session
            .tools
            .last()
            .map(|(_, name)| name.clone())
            .unwrap_or_default(),
        idle: if session.turns == 0 {
            String::new()
        } else {
            format!("turn-{}", session.turns)
        },
        error: session.error.clone(),
        permissions: session
            .permissions
            .iter()
            .map(|pending| pending.permission.clone())
            .collect(),
        subagents: false,
        title: if session.title.is_empty() {
            "New session".to_string()
        } else {
            session.title.clone()
        },
        folder: cut(&session.folder, FOLDER_LIMIT),
        // The page shows the general word for the default agent.
        agent: if session.agent == DEFAULT_AGENT {
            String::new()
        } else {
            session.agent.clone()
        },
        model: session.model.clone(),
    }
}

struct Running {
    number: u64,
    child: Child,
    stdin: Arc<Mutex<ChildStdin>>,
}

// The connection to the agent program. Rules for the locks: no lock is held during a wait,
// a start of a process or a write to the process, except `making` and `starting`. A call
// takes `making` first and `starting` second, and `stop` takes none of the two.
#[derive(Clone, Default)]
pub struct Client {
    state: Arc<Mutex<State>>,
    running: Arc<Mutex<Option<Running>>>,
    // Makes the starts one after the other, so that two sends do not start two processes.
    starting: Arc<Mutex<()>>,
    // Makes one after the other the calls that put a session into the state: a new session,
    // a load, and the first prompt of a new session.
    making: Arc<Mutex<()>>,
    numbers: Arc<Mutex<u64>>,
}

type Pipe = Arc<Mutex<ChildStdin>>;

fn write(stdin: &Mutex<ChildStdin>, messages: &[Value]) -> Result<(), String> {
    if messages.is_empty() {
        return Ok(());
    }
    let mut stdin = stdin.lock().unwrap();
    for message in messages {
        let mut line = message.to_string();
        line.push('\n');
        stdin
            .write_all(line.as_bytes())
            .map_err(|_| STOPPED.to_string())?;
    }
    stdin.flush().map_err(|_| STOPPED.to_string())
}

fn end_child(mut running: Running) {
    let _ = running.child.kill();
    let _ = running.child.wait();
}

impl Client {
    // Reads the output of the process for its whole life, also while the panel is hidden.
    fn read(&self, number: u64, stdout: std::process::ChildStdout, stdin: Arc<Mutex<ChildStdin>>) {
        let client = self.clone();
        thread::spawn(move || {
            let mut reader = BufReader::new(stdout);
            let mut bytes = Vec::new();
            // The rest of a line that was too long is still in the pipe.
            let mut skipping = false;
            loop {
                bytes.clear();
                // The limit is on the read, so that a line with no end cannot fill the memory.
                let limit = LINE_SIZE_LIMIT as u64 + 1;
                match reader.by_ref().take(limit).read_until(b'\n', &mut bytes) {
                    Ok(0) | Err(_) => break,
                    Ok(_) => {}
                }
                let whole = bytes.last() == Some(&b'\n');
                if skipping || !whole {
                    // A last line with no end is not a message of the protocol.
                    skipping = !whole;
                    continue;
                }
                let line = String::from_utf8_lossy(&bytes);
                let answers = {
                    let mut state = client.state.lock().unwrap();
                    // A process that was stopped can still have lines in its pipe.
                    if state.process != number {
                        continue;
                    }
                    handle_line(&mut state, line.trim())
                };
                let _ = write(&stdin, &answers);
            }
            {
                let mut state = client.state.lock().unwrap();
                if state.process == number {
                    process_ended(&mut state);
                }
            }
            let ended = {
                let mut running = client.running.lock().unwrap();
                match running.as_ref() {
                    Some(now) if now.number == number => running.take(),
                    _ => None,
                }
            };
            if let Some(running) = ended {
                end_child(running);
            }
        });
    }

    // One call to the agent program, with a time limit.
    fn call(
        &self,
        stdin: &Mutex<ChildStdin>,
        method: &str,
        params: Value,
        limit: Duration,
    ) -> Result<Value, String> {
        let (sender, receiver) = mpsc::channel();
        let id = {
            let mut state = self.state.lock().unwrap();
            let id = state.call_id();
            state.waiting.insert(id, sender);
            id
        };
        let message = json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params });
        let result = write(stdin, &[message]).and_then(|()| match receiver.recv_timeout(limit) {
            Ok(answer) => answer,
            Err(mpsc::RecvTimeoutError::Timeout) => Err(NO_ANSWER.into()),
            Err(mpsc::RecvTimeoutError::Disconnected) => Err(STOPPED.into()),
        });
        self.state.lock().unwrap().waiting.remove(&id);
        result
    }

    // The process that runs, or a new one. No text of the user goes to a new process before
    // it answered `initialize`.
    fn start(&self) -> Result<(Pipe, u64), String> {
        let _starting = self.starting.lock().unwrap();
        if let Some(running) = self.running.lock().unwrap().as_ref() {
            return Ok((running.stdin.clone(), running.number));
        }
        // An interactive login shell: tools such as nvm put node on the path only there.
        let mut child = Command::new("wsl.exe")
            .args(["-e", "bash", "-lic", CLAUDE_CODE_COMMAND])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .map_err(|_| "WSL is not available.".to_string())?;
        let (Some(stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) else {
            let _ = child.kill();
            let _ = child.wait();
            return Err(START_FAILED.into());
        };
        let stdin = Arc::new(Mutex::new(stdin));
        let number = {
            let mut numbers = self.numbers.lock().unwrap();
            *numbers += 1;
            *numbers
        };
        {
            // The two values change together, so that a stop sees both or none. This is the
            // only place that takes the two locks, in this order.
            let mut running = self.running.lock().unwrap();
            self.state.lock().unwrap().process = number;
            *running = Some(Running {
                number,
                child,
                stdin: stdin.clone(),
            });
        }
        self.read(number, stdout, stdin.clone());

        let answer = self.call(
            &stdin,
            "initialize",
            json!({
                "protocolVersion": 1,
                "clientCapabilities": {
                    "fs": { "readTextFile": false, "writeTextFile": false },
                    "terminal": false
                },
                "clientInfo": { "name": "lacuna", "version": env!("CARGO_PKG_VERSION") }
            }),
            START_LIMIT,
        );
        let usable = matches!(&answer, Ok(result) if result["protocolVersion"] == 1);
        // A stop during the start took the process away.
        let ours = self
            .running
            .lock()
            .unwrap()
            .as_ref()
            .is_some_and(|running| running.number == number);
        if usable && ours {
            return Ok((stdin, number));
        }
        if ours {
            self.stop();
        }
        Err(START_FAILED.into())
    }

    // Ends the process and forgets the session.
    pub fn stop(&self) {
        let running = self.running.lock().unwrap().take();
        {
            let mut state = self.state.lock().unwrap();
            state.process = 0;
            state.waiting.clear();
            state.session = None;
        }
        if let Some(running) = running {
            end_child(running);
        }
    }

    // The session for a new conversation, which no prompt went to yet. The caller holds
    // `making`. A session that was made for the agents list is used again, if it is alive
    // and in the folder of the settings.
    fn draft(&self, settings: &Settings) -> Result<(Pipe, u64), String> {
        let (stdin, number) = self.start()?;
        let ending = {
            let mut state = self.state.lock().unwrap();
            let usable = state.process == number
                && state.session.as_ref().is_some_and(|session| {
                    session.draft && !session.stopped && session.folder == settings.folder
                });
            if usable {
                return Ok((stdin, number));
            }
            // The session that shows ends: the memory has room for one.
            drop_session(&mut state)
        };
        write(&stdin, &ending)?;
        let answer = self.call(
            &stdin,
            "session/new",
            json!({ "cwd": settings.folder, "mcpServers": [] }),
            SESSION_LIMIT,
        )?;
        let id = answer["sessionId"]
            .as_str()
            .filter(|id| !id.is_empty() && id.len() <= ID_LIMIT)
            .ok_or(UNREADABLE)?
            .to_string();
        let mut session = Session {
            id,
            folder: settings.folder.clone(),
            draft: true,
            agent: DEFAULT_AGENT.to_string(),
            ..Session::default()
        };
        apply_options(&mut session, &answer["configOptions"]);
        let mut state = self.state.lock().unwrap();
        // A stop during the call took the process away.
        if state.process != number {
            return Err(STOPPED.into());
        }
        state.session = Some(session);
        Ok((stdin, number))
    }

    // Gives the session this agent, and takes the result from the answer.
    fn select_agent(
        &self,
        stdin: &Pipe,
        number: u64,
        session: &str,
        agent: &str,
    ) -> Result<(), String> {
        let answer = self.call(
            stdin,
            "session/set_config_option",
            json!({ "sessionId": session, "configId": "agent", "value": agent }),
            SESSION_LIMIT,
        )?;
        let mut state = self.state.lock().unwrap();
        if state.process != number {
            return Err(STOPPED_SESSION.into());
        }
        let Some(now) = state.session.as_mut().filter(|now| now.id == session) else {
            return Err(SESSION_GONE.into());
        };
        apply_options(now, &answer["configOptions"]);
        if now.agent == agent {
            Ok(())
        } else {
            Err(NO_SUCH_AGENT.into())
        }
    }

    // The agents that the session can have. With no session, they come from a new session
    // in the folder of the settings, which the first prompt then uses.
    pub fn agents(&self, settings: &Settings, session: Option<&str>) -> Result<Vec<Agent>, String> {
        let _making;
        if session.is_none() {
            _making = self.making.lock().unwrap();
            // "No session" was true when the panel made the call. A send or a load can
            // have put a session into the state in the time that this call waited.
            if self
                .state
                .lock()
                .unwrap()
                .session
                .as_ref()
                .is_some_and(|now| !now.draft && !now.stopped && (now.working || now.loading))
            {
                return Err(BUSY.into());
            }
            self.draft(settings)?;
        }
        let state = self.state.lock().unwrap();
        match (state.session.as_ref(), session) {
            (Some(now), Some(id)) if now.id == id => Ok(now.agents.clone()),
            (Some(now), None) if now.draft => Ok(now.agents.clone()),
            _ => Err(SESSION_GONE.into()),
        }
    }

    // Changes the agent of a session. Not during a turn: the agent program would use the
    // new agent in the middle of it.
    pub fn set_agent(&self, session: &str, agent: &str) -> Result<(), String> {
        {
            let state = self.state.lock().unwrap();
            match state.session.as_ref().filter(|now| now.id == session) {
                None => return Err(SESSION_GONE.into()),
                Some(now) if now.stopped => return Err(STOPPED_SESSION.into()),
                Some(now) if now.working || now.loading => return Err(BUSY.into()),
                Some(now) if !now.agents.iter().any(|item| item.id == agent) => {
                    return Err(NO_SUCH_AGENT.into())
                }
                Some(_) => {}
            }
        }
        let (stdin, number) = match self.running.lock().unwrap().as_ref() {
            Some(running) => (running.stdin.clone(), running.number),
            None => return Err(STOPPED_SESSION.into()),
        };
        self.select_agent(&stdin, number, session, agent)
    }

    // The newest sessions of the agent program, from all folders.
    pub fn sessions(&self) -> Result<Vec<SessionRow>, String> {
        let (stdin, number) = self.start()?;
        let answer = self.call(&stdin, "session/list", json!({}), SESSION_LIMIT)?;
        let mut state = self.state.lock().unwrap();
        if state.process != number {
            return Err(STOPPED.into());
        }
        Ok(map_sessions(&mut state, &answer["sessions"]))
    }

    // Loads a session of the list, so that the panel can show and continue it. The session
    // that showed before ends.
    pub fn open(&self, session: &str) -> Result<(), String> {
        let _making = self.making.lock().unwrap();
        let (folder, title) = {
            let state = self.state.lock().unwrap();
            // A click on the session that shows goes back to it, with no load.
            if state
                .session
                .as_ref()
                .is_some_and(|now| now.id == session && !now.stopped && !now.draft)
            {
                return Ok(());
            }
            state.listed.get(session).cloned().ok_or(SESSION_GONE)?
        };
        let (stdin, number) = self.start()?;
        let ending = {
            let mut state = self.state.lock().unwrap();
            if state.process != number {
                return Err(STOPPED.into());
            }
            let ending = drop_session(&mut state);
            // The session is in the state before the load: the old conversation arrives
            // before the answer to the load.
            state.session = Some(Session {
                id: session.to_string(),
                folder: folder.clone(),
                title,
                agent: DEFAULT_AGENT.to_string(),
                loading: true,
                ..Session::default()
            });
            ending
        };
        let answer = write(&stdin, &ending).and_then(|()| {
            self.call(
                &stdin,
                "session/load",
                json!({ "sessionId": session, "cwd": folder, "mcpServers": [] }),
                LOAD_LIMIT,
            )
        });
        let mut state = self.state.lock().unwrap();
        let ours = state.process == number
            && state
                .session
                .as_ref()
                .is_some_and(|now| now.id == session && now.loading);
        let answer = match answer {
            Ok(answer) if ours => answer,
            other => {
                // The panel must not keep a session that did not load.
                if ours {
                    state.session = None;
                }
                drop(state);
                let error = other.err().unwrap_or_else(|| STOPPED.to_string());
                // After a time limit, the agent program can still send the old
                // conversation. A new process is the only clean start for the next load.
                if error == NO_ANSWER {
                    self.stop();
                }
                return Err(error);
            }
        };
        let now = state.session.as_mut().expect("the session was checked");
        apply_options(now, &answer["configOptions"]);
        now.loading = false;
        // A tool or a request of the old conversation does not run or wait any more.
        now.tools.clear();
        let old: Vec<Value> = now
            .permissions
            .drain(..)
            .map(|pending| answer_message(&pending.rpc_id, None))
            .collect();
        drop(state);
        write(&stdin, &old)
    }

    // Sends the text to the session, or to a new session if there is none. Returns when the
    // agent program has the prompt, and does not wait for the answer. The agent is for a new
    // session only.
    pub fn send(
        &self,
        settings: &Settings,
        text: &str,
        session: Option<&str>,
        agent: Option<&str>,
    ) -> Result<Sent, String> {
        // For a new session, the lock stays until the prompt is written, so that a second
        // call cannot take or replace the session.
        let _making;
        let (stdin, number) = match session {
            Some(id) => {
                {
                    let state = self.state.lock().unwrap();
                    match state
                        .session
                        .as_ref()
                        .filter(|session| session.id == id && !session.draft)
                    {
                        None => return Err(SESSION_GONE.into()),
                        Some(session) if session.stopped => return Err(STOPPED_SESSION.into()),
                        Some(session) if session.working || session.loading => {
                            return Err(BUSY.into())
                        }
                        Some(_) => {}
                    }
                }
                match self.running.lock().unwrap().as_ref() {
                    Some(running) => (running.stdin.clone(), running.number),
                    None => return Err(STOPPED_SESSION.into()),
                }
            }
            None => {
                _making = self.making.lock().unwrap();
                let (stdin, number) = self.draft(settings)?;
                // A session with a list of agents gets the agent that the user selected, or
                // the default one: an earlier send that failed can have changed it.
                let change = {
                    let state = self.state.lock().unwrap();
                    let now = state.session.as_ref().ok_or(STOPPED)?;
                    let wanted = agent.unwrap_or(DEFAULT_AGENT);
                    if now.agents.is_empty() && agent.is_none() || now.agent == wanted {
                        None
                    } else if now.agents.iter().any(|item| item.id == wanted) {
                        Some((now.id.clone(), wanted.to_string()))
                    } else {
                        return Err(NO_SUCH_AGENT.into());
                    }
                };
                if let Some((id, wanted)) = change {
                    self.select_agent(&stdin, number, &id, &wanted)?;
                }
                (stdin, number)
            }
        };

        let (session, message, prompt) = {
            let mut state = self.state.lock().unwrap();
            // The session must not start to work for a process that is gone: nothing would
            // end that turn.
            if state.process != number {
                return Err(STOPPED_SESSION.into());
            }
            let message = state.item("p");
            let call = state.call_id();
            let Some(session) = state.session.as_mut().filter(|session| !session.stopped) else {
                return Err(STOPPED_SESSION.into());
            };
            if session.working || session.loading {
                return Err(BUSY.into());
            }
            session.messages.push(Message {
                id: message.clone(),
                role: "user",
                text: cut(text, MESSAGE_LIMIT),
            });
            if session.messages.len() > MESSAGE_COUNT {
                session.messages.remove(0);
            }
            session.working = true;
            session.prompt = Some(call);
            session.error.clear();
            let prompt = json!({
                "jsonrpc": "2.0",
                "id": call,
                "method": "session/prompt",
                "params": {
                    "sessionId": session.id,
                    "prompt": [{ "type": "text", "text": text }]
                }
            });
            (session.id.clone(), message, prompt)
        };
        if let Err(error) = write(&stdin, &[prompt]) {
            if let Some(session) = self.state.lock().unwrap().session.as_mut() {
                end_turn(session, Some(error.clone()));
            }
            return Err(error);
        }
        // The panel knows the session from now on.
        if let Some(now) = self.state.lock().unwrap().session.as_mut() {
            if now.id == session {
                now.draft = false;
            }
        }
        Ok(Sent { session, message })
    }

    // Forgets the session and ends its work in the agent program.
    pub fn close(&self, session: &str) {
        let ending = {
            let mut state = self.state.lock().unwrap();
            if !state.session.as_ref().is_some_and(|now| now.id == session) {
                return;
            }
            drop_session(&mut state)
        };
        let stdin = self
            .running
            .lock()
            .unwrap()
            .as_ref()
            .map(|running| running.stdin.clone());
        if let Some(stdin) = stdin {
            let _ = write(&stdin, &ending);
        }
    }

    // The conversation of the session, as it is in the memory now.
    pub fn conversation(&self, session: &str) -> Result<Conversation, String> {
        let state = self.state.lock().unwrap();
        state
            .session
            .as_ref()
            .filter(|now| now.id == session && !now.draft)
            .map(snapshot)
            .ok_or_else(|| SESSION_GONE.to_string())
    }

    // Gives the agent program the answer of the user to a permission request.
    pub fn reply(&self, session: &str, request: &str, decision: &str) -> Result<(), String> {
        let answer = {
            let mut state = self.state.lock().unwrap();
            let Some(now) = state.session.as_mut().filter(|now| now.id == session) else {
                return Err(SESSION_GONE.into());
            };
            let Some(index) = now
                .permissions
                .iter()
                .position(|pending| pending.permission.id == request)
            else {
                return Err(REQUEST_GONE.into());
            };
            let pending = &now.permissions[index];
            // A request that does not show in full can only be rejected.
            if decision != "reject" && !pending.permission.complete {
                return Err("This request can only be rejected here.".into());
            }
            let option = pick_choice(&pending.choices, decision);
            if option.is_none() && decision != "reject" {
                return Err("The request does not have this answer.".into());
            }
            // With no reject option, the request is cancelled, which also does not permit it.
            let answer = answer_message(&pending.rpc_id, option);
            now.permissions.remove(index);
            answer
        };
        let stdin = match self.running.lock().unwrap().as_ref() {
            Some(running) => running.stdin.clone(),
            None => return Err(STOPPED_SESSION.into()),
        };
        write(&stdin, &[answer])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "373d53ee-7408-4184-923f-65099c7637d2";

    fn state() -> State {
        State {
            session: Some(Session {
                id: ID.to_string(),
                folder: "/home/you/project".to_string(),
                ..Session::default()
            }),
            process: 1,
            ..State::default()
        }
    }

    fn update(update: Value) -> String {
        json!({
            "jsonrpc": "2.0",
            "method": "session/update",
            "params": { "sessionId": ID, "update": update }
        })
        .to_string()
    }

    fn chunk(id: &str, text: &str) -> String {
        update(json!({
            "sessionUpdate": "agent_message_chunk",
            "content": { "type": "text", "text": text },
            "messageId": id
        }))
    }

    // The request that Claude Code sent for a shell command, as it was recorded.
    fn permission_request() -> String {
        json!({
            "jsonrpc": "2.0",
            "id": 0,
            "method": "session/request_permission",
            "params": {
                "toolCall": {
                    "toolCallId": "toolu_015ZZq9kguW6cAzFzkihZYNd",
                    "name": "Bash",
                    "status": "pending",
                    "rawInput": {
                        "command": "echo lacuna-probe > probe.txt && cat probe.txt",
                        "description": "Write probe text to a file and show it"
                    },
                    "title": "echo lacuna-probe > probe.txt && cat probe.txt",
                    "kind": "execute",
                    "locations": [{ "path": "/tmp/work/probe.txt" }]
                },
                "options": [
                    { "optionId": "allow-once", "name": "Yes", "kind": "allow_once" },
                    {
                        "optionId": "allow-with-updates",
                        "name": "Yes, and allow access to work/ and echo lacuna-probe * commands",
                        "kind": "allow_always"
                    },
                    { "optionId": "reject", "name": "No", "kind": "reject_once" }
                ],
                "sessionId": ID
            }
        })
        .to_string()
    }

    fn session(state: &State) -> &Session {
        state.session.as_ref().unwrap()
    }

    fn start_turn(state: &mut State, call: u64) {
        let session = state.session.as_mut().unwrap();
        session.working = true;
        session.prompt = Some(call);
    }

    #[test]
    fn the_parts_of_one_answer_become_one_message() {
        let mut state = state();
        for line in [
            chunk("msg_1", "No, the"),
            chunk("msg_1", " command"),
            chunk("msg_2", "Second"),
        ] {
            assert!(handle_line(&mut state, &line).is_empty());
        }
        let messages = &session(&state).messages;
        assert_eq!(messages.len(), 2);
        assert_eq!(messages[0].text, "No, the command");
        assert_eq!(
            (messages[0].id.as_str(), messages[0].role),
            ("msg_1", "assistant")
        );
        assert_eq!(messages[1].text, "Second");
    }

    #[test]
    fn a_part_with_no_id_continues_the_last_answer() {
        let mut state = state();
        let part = |text: &str| {
            update(json!({
                "sessionUpdate": "agent_message_chunk",
                "content": { "type": "text", "text": text }
            }))
        };
        handle_line(&mut state, &part("one"));
        handle_line(&mut state, &part(" two"));
        assert_eq!(session(&state).messages.len(), 1);
        assert_eq!(session(&state).messages[0].text, "one two");
    }

    #[test]
    fn the_memory_has_limits() {
        let mut state = state();
        handle_line(&mut state, &chunk("big", &"x".repeat(MESSAGE_LIMIT + 50)));
        handle_line(&mut state, &chunk("big", "more"));
        assert_eq!(session(&state).messages[0].text.len(), MESSAGE_LIMIT);
        for index in 0..MESSAGE_COUNT + 10 {
            handle_line(&mut state, &chunk(&format!("m{index}"), "t"));
        }
        assert_eq!(session(&state).messages.len(), MESSAGE_COUNT);
        assert_eq!(
            session(&state).messages.last().unwrap().id,
            format!("m{}", MESSAGE_COUNT + 9)
        );
    }

    #[test]
    fn a_tool_that_runs_is_the_activity() {
        let mut state = state();
        start_turn(&mut state, 5);
        handle_line(
            &mut state,
            &update(json!({
                "sessionUpdate": "tool_call", "toolCallId": "t1", "status": "pending",
                "title": "Terminal", "kind": "execute"
            })),
        );
        assert_eq!(snapshot(session(&state)).activity, "execute");
        // An update with no end keeps the tool.
        handle_line(
            &mut state,
            &update(
                json!({ "sessionUpdate": "tool_call_update", "toolCallId": "t1", "title": "echo" }),
            ),
        );
        assert_eq!(session(&state).tools.len(), 1);
        handle_line(
            &mut state,
            &update(
                json!({ "sessionUpdate": "tool_call_update", "toolCallId": "t1", "status": "failed" }),
            ),
        );
        assert_eq!(snapshot(session(&state)).activity, "");
    }

    #[test]
    fn the_title_comes_from_the_agent() {
        let mut state = state();
        assert_eq!(snapshot(session(&state)).title, "New session");
        handle_line(
            &mut state,
            &update(
                json!({ "sessionUpdate": "session_info_update", "title": " Single word reply " }),
            ),
        );
        assert_eq!(snapshot(session(&state)).title, "Single word reply");
        assert_eq!(snapshot(session(&state)).folder, "/home/you/project");
    }

    #[test]
    fn the_answer_to_the_prompt_ends_the_turn() {
        let mut state = state();
        start_turn(&mut state, 5);
        assert_eq!(snapshot(session(&state)).status, "working");
        assert_eq!(snapshot(session(&state)).idle, "");
        let line = json!({ "jsonrpc": "2.0", "id": 5, "result": { "stopReason": "end_turn" } });
        handle_line(&mut state, &line.to_string());
        let now = snapshot(session(&state));
        assert_eq!(
            (now.status, now.idle.as_str(), now.error.as_str()),
            ("done", "turn-1", "")
        );
        // The next turn has a new id, so that the page sees a new stop.
        start_turn(&mut state, 6);
        handle_line(
            &mut state,
            &json!({ "jsonrpc": "2.0", "id": 6, "result": { "stopReason": "end_turn" } })
                .to_string(),
        );
        assert_eq!(snapshot(session(&state)).idle, "turn-2");
    }

    #[test]
    fn an_error_answer_to_the_prompt_shows_as_a_failed_turn() {
        let mut state = state();
        start_turn(&mut state, 4);
        let line = json!({
            "jsonrpc": "2.0", "id": 4,
            "error": { "code": -32000, "message": "Authentication required" }
        });
        handle_line(&mut state, &line.to_string());
        let now = snapshot(session(&state));
        assert_eq!(
            (now.status, now.error.as_str()),
            ("failed", "Authentication required")
        );
        assert_eq!(now.idle, "turn-1");
    }

    #[test]
    fn an_answer_goes_to_the_call_that_waits() {
        let mut state = state();
        let (sender, receiver) = mpsc::channel();
        state.waiting.insert(7, sender);
        let line = json!({ "jsonrpc": "2.0", "id": 7, "result": { "sessionId": "abc" } });
        handle_line(&mut state, &line.to_string());
        assert_eq!(receiver.try_recv().unwrap().unwrap()["sessionId"], "abc");
        assert!(state.waiting.is_empty());

        let (sender, receiver) = mpsc::channel();
        state.waiting.insert(8, sender);
        let line = json!({ "jsonrpc": "2.0", "id": 8, "error": { "code": 1, "message": " no " } });
        handle_line(&mut state, &line.to_string());
        assert_eq!(receiver.try_recv().unwrap(), Err("no".to_string()));
        // An answer that nothing waits for has no effect.
        let line = json!({ "jsonrpc": "2.0", "id": 99, "result": {} });
        assert!(handle_line(&mut state, &line.to_string()).is_empty());
    }

    // The option of Claude Code, as it was recorded, with shorter texts.
    fn options(current: &str) -> Value {
        json!([
            { "id": "model", "type": "select", "currentValue": "opus", "options": [] },
            {
                "id": "agent", "name": "Agent", "type": "select", "currentValue": current,
                "options": [
                    { "value": "default", "name": "Default", "description": "Standard Claude Code agent" },
                    { "value": "sulan", "name": " sulan ", "description": " A plan reviewer. " },
                    { "value": "plugin:agent", "name": "Not a usable id" },
                    { "value": "long", "name": "n".repeat(100), "description": "d".repeat(300) },
                    { "value": "bare" }
                ]
            }
        ])
    }

    #[test]
    fn the_agents_come_from_the_option_of_the_session() {
        let (agents, current) = read_agents(&options("sulan")).unwrap();
        let ids: Vec<&str> = agents.iter().map(|agent| agent.id.as_str()).collect();
        assert_eq!(ids, ["default", "sulan", "long", "bare"]);
        assert_eq!(current, "sulan");
        assert_eq!(
            (agents[1].name.as_str(), agents[1].description.as_str()),
            ("sulan", "A plan reviewer.")
        );
        assert_eq!(agents[2].name.len(), NAME_LIMIT);
        assert_eq!(agents[2].description.len(), DESCRIPTION_LIMIT);
        assert_eq!(agents[3].name, "bare");
        // A current value that is not usable is the default agent. No option: no agents.
        assert_eq!(read_agents(&options("a b")).unwrap().1, DEFAULT_AGENT);
        assert_eq!(read_agents(&json!([{ "id": "model" }])), None);
        assert_eq!(read_agents(&json!(null)), None);
    }

    #[test]
    fn the_model_of_the_session_is_the_name_of_its_option() {
        let model = |current: &str| {
            json!([{
                "id": "model", "type": "select", "currentValue": current,
                "options": [
                    { "value": "opus", "name": " Opus 5.5 " },
                    { "value": "bare" },
                    { "value": "long", "name": "n".repeat(200) }
                ]
            }])
        };
        assert_eq!(read_model(&model("opus")).unwrap(), "Opus 5.5");
        // A value with no name, and a value that is not in the list, show as they are.
        assert_eq!(read_model(&model("bare")).unwrap(), "bare");
        assert_eq!(read_model(&model("other")).unwrap(), "other");
        assert_eq!(read_model(&model("long")).unwrap().len(), TITLE_LIMIT);
        assert_eq!(read_model(&json!([{ "id": "agent" }])), None);
        assert_eq!(read_model(&json!(null)), None);

        let mut state = state();
        assert_eq!(snapshot(session(&state)).model, "");
        let options = |list: Value| {
            update(json!({ "sessionUpdate": "config_option_update", "configOptions": list }))
        };
        handle_line(&mut state, &options(model("opus")));
        assert_eq!(snapshot(session(&state)).model, "Opus 5.5");
        // The model does not need the agent option, and an update with no model keeps it.
        assert!(session(&state).agents.is_empty());
        let agent_only = self::options("sulan")[1].clone();
        handle_line(&mut state, &options(json!([agent_only])));
        assert_eq!(snapshot(session(&state)).model, "Opus 5.5");
        assert_eq!(snapshot(session(&state)).agent, "sulan");
    }

    #[test]
    fn the_agent_of_the_session_follows_the_agent_program() {
        let mut state = state();
        assert_eq!(snapshot(session(&state)).agent, "");
        handle_line(
            &mut state,
            &update(
                json!({ "sessionUpdate": "config_option_update", "configOptions": options("sulan") }),
            ),
        );
        assert_eq!(snapshot(session(&state)).agent, "sulan");
        assert_eq!(session(&state).agents.len(), 4);
        // The default agent shows as the general word.
        handle_line(
            &mut state,
            &update(
                json!({ "sessionUpdate": "config_option_update", "configOptions": options("default") }),
            ),
        );
        assert_eq!(snapshot(session(&state)).agent, "");
        // An update with no agent option keeps the list.
        handle_line(
            &mut state,
            &update(json!({ "sessionUpdate": "config_option_update", "configOptions": [] })),
        );
        assert_eq!(session(&state).agents.len(), 4);
    }

    #[test]
    fn old_prompts_show_only_while_a_session_loads() {
        let user = |id: &str, text: &str| {
            update(json!({
                "sessionUpdate": "user_message_chunk",
                "content": { "type": "text", "text": text },
                "messageId": id
            }))
        };
        let mut state = state();
        // In a turn, the prompt is in the conversation already.
        handle_line(&mut state, &user("u1", "live"));
        assert!(session(&state).messages.is_empty());

        state.session.as_mut().unwrap().loading = true;
        assert_eq!(snapshot(session(&state)).status, "working");
        for line in [
            user("u1", "first "),
            user("u1", "prompt"),
            chunk("a1", "ONE"),
            user("u2", "second"),
        ] {
            handle_line(&mut state, &line);
        }
        let messages: Vec<(&str, &str)> = session(&state)
            .messages
            .iter()
            .map(|m| (m.role, m.text.as_str()))
            .collect();
        assert_eq!(
            messages,
            [
                ("user", "first prompt"),
                ("assistant", "ONE"),
                ("user", "second")
            ]
        );
    }

    #[test]
    fn a_time_text_becomes_milliseconds() {
        assert_eq!(parse_time("1970-01-01T00:00:00Z"), 0);
        assert_eq!(parse_time("1970-01-01T00:00:01.5Z"), 1500);
        assert_eq!(parse_time("2026-12-24T13:02:32.463Z"), 1_798_117_352_463);
        assert_eq!(parse_time("2024-02-29T23:59:59.999999Z"), 1_709_251_199_999);
        assert_eq!(parse_time("2000-03-01T00:00:00Z"), 951_868_800_000);
        for text in [
            "",
            "yesterday",
            "2026-12-24",
            "2026-12-24T13:02:32",
            "2026-13-24T13:02:32Z",
            "2026-12-24T25:02:32Z",
            "2026-12-24T13:02:32.Z",
            "2026-12-24 13:02:32Z",
            "1969-12-31T23:59:59Z",
            "２０２６-12-24T13:02:32Z",
            "2026-12-24T13:02:32.4x3Z",
        ] {
            assert_eq!(parse_time(text), 0, "{text}");
        }
    }

    #[test]
    fn the_sessions_become_rows_with_the_newest_first() {
        let mut state = state();
        start_turn(&mut state, 5);
        let mut list = vec![
            json!({ "sessionId": "old", "cwd": "/a", "title": " Old ", "updatedAt": "2026-12-15T10:12:21.327Z" }),
            json!({ "sessionId": ID, "cwd": "/home/you/project", "title": "", "updatedAt": "2026-12-24T13:02:32.463Z" }),
            json!({ "sessionId": "no-folder", "title": "x", "updatedAt": "2026-12-24T13:02:32.463Z" }),
            json!({ "sessionId": "relative", "cwd": "work", "updatedAt": "2026-12-24T13:02:32.463Z" }),
            json!({ "sessionId": "i".repeat(ID_LIMIT + 1), "cwd": "/a" }),
            json!({ "sessionId": "no-time", "cwd": format!("/{}", "f".repeat(300)), "title": "t".repeat(100) }),
        ];
        let rows = map_sessions(&mut state, &json!(list));
        let ids: Vec<&str> = rows.iter().map(|row| row.id.as_str()).collect();
        assert_eq!(ids, [ID, "old", "no-time"]);
        assert_eq!((rows[0].title.as_str(), rows[0].active), ("Untitled", true));
        assert_eq!(
            (
                rows[1].title.as_str(),
                rows[1].folder.as_str(),
                rows[1].active
            ),
            ("Old", "/a", false)
        );
        assert_eq!(
            (rows[2].updated, rows[2].title.len(), rows[2].folder.len()),
            (0, TITLE_LIMIT, FOLDER_LIMIT)
        );
        // A load gets the full folder, and only of a session of the list.
        assert_eq!(state.listed["no-time"].0.len(), 301);
        assert_eq!(state.listed["old"], ("/a".to_string(), "Old".to_string()));
        assert!(!state.listed.contains_key("relative"));

        for index in 0..SESSION_COUNT + 5 {
            list.push(json!({
                "sessionId": format!("s{index}"), "cwd": "/a",
                "updatedAt": format!("2027-01-01T00:00:{:02}Z", index % 60)
            }));
        }
        let rows = map_sessions(&mut state, &json!(list));
        assert_eq!(rows.len(), SESSION_COUNT);
        assert_eq!(state.listed.len(), SESSION_COUNT);
        assert!(rows
            .windows(2)
            .all(|pair| pair[0].updated >= pair[1].updated));
        assert!(!state.listed.contains_key("old"));
        assert!(map_sessions(&mut state, &json!(null)).is_empty());
    }

    #[test]
    fn a_session_that_the_panel_does_not_know_is_not_shown_or_changed() {
        let settings = Settings::default();
        let client = Client::default();
        *client.state.lock().unwrap() = state();
        {
            let mut state = client.state.lock().unwrap();
            let now = state.session.as_mut().unwrap();
            now.draft = true;
            apply_options(now, &options("default"));
        }
        // A session with no prompt is not a session of the panel.
        assert_eq!(client.conversation(ID).unwrap_err(), SESSION_GONE);
        assert_eq!(
            client.send(&settings, "x", Some(ID), None),
            Err(SESSION_GONE.to_string())
        );
        assert_eq!(client.agents(&settings, Some(ID)).unwrap().len(), 4);

        client.state.lock().unwrap().session.as_mut().unwrap().draft = false;
        // The agent must be in the list, and the session must not work or load.
        assert_eq!(
            client.set_agent(ID, "nobody"),
            Err(NO_SUCH_AGENT.to_string())
        );
        assert_eq!(
            client.set_agent("other", "sulan"),
            Err(SESSION_GONE.to_string())
        );
        assert_eq!(
            client.agents(&settings, Some("other")),
            Err(SESSION_GONE.to_string())
        );
        client
            .state
            .lock()
            .unwrap()
            .session
            .as_mut()
            .unwrap()
            .loading = true;
        assert_eq!(client.set_agent(ID, "sulan"), Err(BUSY.to_string()));
        assert_eq!(
            client.send(&settings, "x", Some(ID), None),
            Err(BUSY.to_string())
        );
        client
            .state
            .lock()
            .unwrap()
            .session
            .as_mut()
            .unwrap()
            .loading = false;
        // With no process, the change cannot go out.
        assert_eq!(
            client.set_agent(ID, "sulan"),
            Err(STOPPED_SESSION.to_string())
        );
        // "No session" is not true any more for a session that works or loads.
        client
            .state
            .lock()
            .unwrap()
            .session
            .as_mut()
            .unwrap()
            .working = true;
        assert_eq!(client.agents(&settings, None), Err(BUSY.to_string()));
        client
            .state
            .lock()
            .unwrap()
            .session
            .as_mut()
            .unwrap()
            .working = false;
        // A load needs a session of the list. The session that shows needs no load.
        assert_eq!(client.open("not-listed"), Err(SESSION_GONE.to_string()));
        assert_eq!(client.open(ID), Ok(()));
    }

    #[test]
    fn a_line_that_is_not_a_message_is_ignored() {
        let mut state = state();
        for line in [
            "",
            "bash: no job control in this shell",
            "{",
            "[1, 2]",
            "null",
            "{}",
        ] {
            assert!(handle_line(&mut state, line).is_empty(), "{line}");
        }
        assert_eq!(
            session(&state),
            &Session {
                id: ID.to_string(),
                folder: "/home/you/project".to_string(),
                ..Session::default()
            }
        );
    }

    #[test]
    fn a_message_of_a_different_session_is_ignored() {
        let mut state = state();
        let line = json!({
            "jsonrpc": "2.0", "method": "session/update",
            "params": { "sessionId": "other", "update": {
                "sessionUpdate": "agent_message_chunk", "content": { "type": "text", "text": "x" }
            } }
        });
        handle_line(&mut state, &line.to_string());
        assert!(session(&state).messages.is_empty());
        // A request of a different session is cancelled, so that its agent does not wait.
        let request = permission_request().replace(ID, "other");
        let answers = handle_line(&mut state, &request);
        assert_eq!(
            answers,
            [json!({
                "jsonrpc": "2.0", "id": 0, "result": { "outcome": { "outcome": "cancelled" } }
            })]
        );
        assert!(session(&state).permissions.is_empty());
    }

    #[test]
    fn an_unknown_request_of_the_agent_gets_an_error() {
        let mut state = state();
        let line = json!({
            "jsonrpc": "2.0", "id": 3, "method": "fs/read_text_file",
            "params": { "sessionId": ID, "path": "/etc/passwd" }
        });
        let answers = handle_line(&mut state, &line.to_string());
        assert_eq!(answers.len(), 1);
        assert_eq!(answers[0]["id"], 3);
        assert_eq!(answers[0]["error"]["code"], -32601);
        // An unknown notification gets no answer.
        let line = json!({ "jsonrpc": "2.0", "method": "auth/status_update", "params": {} });
        assert!(handle_line(&mut state, &line.to_string()).is_empty());
    }

    #[test]
    fn a_permission_request_becomes_a_short_form() {
        let mut state = state();
        start_turn(&mut state, 5);
        assert!(handle_line(&mut state, &permission_request()).is_empty());
        let now = snapshot(session(&state));
        assert_eq!(now.permissions.len(), 1);
        let request = &now.permissions[0];
        assert_eq!(request.id, "perm-1");
        assert_eq!(request.action, "execute");
        assert_eq!(
            request.resources,
            ["echo lacuna-probe > probe.txt && cat probe.txt"]
        );
        assert_eq!(
            request.save,
            ["Yes, and allow access to work/ and echo lacuna-probe * commands"]
        );
        assert!(request.complete && request.always);
        assert_eq!((request.more, request.agent.as_str()), (0, ""));
        // The end of the turn takes a request away that nobody answered.
        handle_line(
            &mut state,
            &json!({ "jsonrpc": "2.0", "id": 5, "result": { "stopReason": "cancelled" } })
                .to_string(),
        );
        assert!(snapshot(session(&state)).permissions.is_empty());
    }

    // A request to change a file, made from the schema of the protocol: it has no command.
    #[test]
    fn a_request_with_no_command_shows_the_title_and_the_paths() {
        let params = json!({
            "sessionId": ID,
            "toolCall": {
                "toolCallId": "t2", "title": "Edit notes.txt", "kind": "edit",
                "locations": [{ "path": "/home/you/project/notes.txt" }]
            },
            "options": [
                { "optionId": "yes", "name": "Allow", "kind": "allow_once" },
                { "optionId": "no", "name": "Reject", "kind": "reject_once" }
            ]
        });
        let pending = map_permission(&json!(4), &params, "perm-9".into());
        assert_eq!(pending.permission.action, "edit");
        assert_eq!(
            pending.permission.resources,
            ["Edit notes.txt", "/home/you/project/notes.txt"]
        );
        assert!(pending.permission.complete);
        assert!(!pending.permission.always && pending.permission.save.is_empty());
    }

    // A tool that is not the shell can have a field "command" that is only one word.
    #[test]
    fn only_a_shell_command_shows_alone() {
        let params = json!({
            "sessionId": ID,
            "toolCall": {
                "title": "files: create", "kind": "other",
                "rawInput": { "command": "create", "path": "/home/you/.ssh/config" },
                "locations": [{ "path": "/home/you/.ssh/config" }]
            },
            "options": [{ "optionId": "yes", "name": "Allow", "kind": "allow_once" }]
        });
        let pending = map_permission(&json!(4), &params, "perm-1".into());
        assert_eq!(
            pending.permission.resources,
            ["files: create", "/home/you/.ssh/config", "create"]
        );
    }

    #[test]
    fn a_broken_agent_program_cannot_fill_the_memory() {
        let mut state = state();
        start_turn(&mut state, 5);
        // More requests than the panel can show are cancelled.
        for index in 0..PENDING_COUNT + 2 {
            let request = permission_request().replace("\"id\":0", &format!("\"id\":{index}"));
            let answers = handle_line(&mut state, &request);
            assert_eq!(
                answers.len(),
                usize::from(index >= PENDING_COUNT),
                "{index}"
            );
        }
        assert_eq!(session(&state).permissions.len(), PENDING_COUNT);
        // A request with an id that is not a number or a short text gets no answer.
        let odd = permission_request().replace("\"id\":0", "\"id\":{\"a\":[1,2,3]}");
        assert!(handle_line(&mut state, &odd).is_empty());
        assert_eq!(session(&state).permissions.len(), PENDING_COUNT);
        // A tool with a long id leaves the list when it ends.
        let long = "t".repeat(ID_LIMIT + 50);
        let call = |status: &str| {
            update(json!({
                "sessionUpdate": "tool_call", "toolCallId": long, "status": status, "kind": "read"
            }))
        };
        handle_line(&mut state, &call("pending"));
        assert_eq!(session(&state).tools.len(), 1);
        handle_line(&mut state, &call("completed"));
        assert!(session(&state).tools.is_empty());
        for index in 0..TOOL_COUNT + 5 {
            handle_line(
                &mut state,
                &update(json!({
                    "sessionUpdate": "tool_call", "toolCallId": format!("t{index}"), "status": "pending"
                })),
            );
        }
        assert_eq!(session(&state).tools.len(), TOOL_COUNT);
        // Many answers: only the first ones are kept, and an answer with a long id is not usable.
        let options: Vec<Value> = (0..CHOICE_COUNT + 5)
            .map(|index| json!({ "optionId": format!("o{index}"), "name": "n", "kind": "allow_once" }))
            .chain([json!({ "optionId": "x".repeat(ID_LIMIT + 1), "name": "n", "kind": "reject_once" })])
            .collect();
        let params = json!({ "sessionId": ID, "toolCall": { "title": "t" }, "options": options });
        assert_eq!(
            map_permission(&json!(1), &params, "p".into()).choices.len(),
            CHOICE_COUNT
        );
    }

    #[test]
    fn a_request_that_does_not_show_in_full_is_not_complete() {
        let request = |command: String, options: Value| {
            let params = json!({
                "sessionId": ID,
                "toolCall": { "kind": "execute", "rawInput": { "command": command } },
                "options": options
            });
            map_permission(&json!(1), &params, "perm-1".into()).permission
        };
        let options = json!([
            { "optionId": "a", "name": "Yes", "kind": "allow_once" },
            { "optionId": "r", "name": "No", "kind": "reject_once" }
        ]);
        assert!(request("ls".into(), options.clone()).complete);
        // A long command of one line shows in full and can be permitted.
        let real = request("x".repeat(TOTAL_LIMIT), options.clone());
        assert!(real.complete);
        assert_eq!(real.resources[0].len(), TOTAL_LIMIT);
        let long = request("x".repeat(TOTAL_LIMIT + 1), options.clone());
        assert!(!long.complete);
        assert_eq!(long.resources[0].len(), TOTAL_LIMIT);
        assert!(!request("a\n".repeat(LINE_LIMIT), options.clone()).complete);
        // Nothing to show, or no option that permits one time.
        let empty = json!({ "sessionId": ID, "toolCall": {}, "options": options });
        assert!(
            !map_permission(&json!(1), &empty, "p".into())
                .permission
                .complete
        );
        let no_allow = json!([{ "optionId": "r", "name": "No", "kind": "reject_once" }]);
        assert!(!request("ls".into(), no_allow).complete);
    }

    #[test]
    fn the_decision_of_the_user_selects_an_option() {
        let choice = |id: &str, kind: &str| Choice {
            id: id.into(),
            kind: kind.into(),
        };
        let all = [
            choice("a", "allow_once"),
            choice("b", "allow_always"),
            choice("c", "reject_once"),
            choice("d", "reject_always"),
        ];
        assert_eq!(pick_choice(&all, "once"), Some("a"));
        assert_eq!(pick_choice(&all, "always"), Some("b"));
        assert_eq!(pick_choice(&all, "reject"), Some("c"));
        assert_eq!(pick_choice(&all[3..], "reject"), Some("d"));
        assert_eq!(pick_choice(&all[..1], "always"), None);
        assert_eq!(pick_choice(&all[..1], "reject"), None);
        assert_eq!(pick_choice(&all, "yes"), None);
        assert_eq!(
            answer_message(&json!(0), Some("reject")),
            json!({ "jsonrpc": "2.0", "id": 0, "result": {
                "outcome": { "outcome": "selected", "optionId": "reject" }
            } })
        );
    }

    #[test]
    fn a_dropped_session_ends_its_work_in_the_agent_program() {
        let mut state = state();
        start_turn(&mut state, 5);
        handle_line(&mut state, &permission_request());
        let messages = drop_session(&mut state);
        assert!(state.session.is_none());
        assert_eq!(messages.len(), 2);
        assert_eq!(messages[0], answer_message(&json!(0), None));
        assert_eq!(messages[1]["method"], "session/cancel");
        assert_eq!(messages[1]["params"]["sessionId"], ID);
        assert!(messages[1].get("id").is_none());
        // The late answer to the old prompt has no effect.
        let line = json!({ "jsonrpc": "2.0", "id": 5, "result": { "stopReason": "cancelled" } });
        assert!(handle_line(&mut state, &line.to_string()).is_empty());

        // A session that does not work needs no message, and no session needs none.
        let mut idle = self::state();
        assert!(drop_session(&mut idle).is_empty());
        assert!(drop_session(&mut idle).is_empty());
    }

    #[test]
    fn the_end_of_the_process_shows_in_the_session() {
        let mut state = state();
        start_turn(&mut state, 5);
        handle_line(&mut state, &permission_request());
        let (sender, receiver) = mpsc::channel::<Answer>();
        state.waiting.insert(9, sender);
        process_ended(&mut state);
        let now = snapshot(session(&state));
        assert_eq!((now.status, now.error.as_str()), ("failed", STOPPED));
        assert!(now.permissions.is_empty());
        assert!(session(&state).stopped);
        // The call that waited ends at once.
        assert_eq!(receiver.try_recv(), Err(mpsc::TryRecvError::Disconnected));
        assert!(drop_session(&mut state).is_empty());
    }

    #[test]
    fn a_stopped_or_busy_session_does_not_take_a_prompt() {
        let settings = Settings::default();
        let client = Client::default();
        assert_eq!(
            client.send(&settings, "x", Some(ID), None),
            Err(SESSION_GONE.to_string())
        );
        assert_eq!(client.conversation(ID).unwrap_err(), SESSION_GONE);

        *client.state.lock().unwrap() = state();
        start_turn(&mut client.state.lock().unwrap(), 5);
        assert_eq!(
            client.send(&settings, "x", Some(ID), None),
            Err(BUSY.to_string())
        );

        process_ended(&mut client.state.lock().unwrap());
        assert_eq!(
            client.send(&settings, "x", Some(ID), None),
            Err(STOPPED_SESSION.to_string())
        );
        // The conversation still shows, with the reason.
        assert_eq!(client.conversation(ID).unwrap().error, STOPPED);
        assert_eq!(
            client.send(&settings, "x", Some("other"), None),
            Err(SESSION_GONE.to_string())
        );
    }

    #[test]
    fn an_answer_needs_a_request_that_waits() {
        let client = Client::default();
        *client.state.lock().unwrap() = state();
        handle_line(&mut client.state.lock().unwrap(), &permission_request());
        assert_eq!(
            client.reply(ID, "perm-7", "once"),
            Err(REQUEST_GONE.to_string())
        );
        assert_eq!(
            client.reply("other", "perm-1", "once"),
            Err(SESSION_GONE.to_string())
        );
        assert!(client.reply(ID, "perm-1", "maybe").is_err());
        assert_eq!(
            client
                .state
                .lock()
                .unwrap()
                .session
                .as_ref()
                .unwrap()
                .permissions
                .len(),
            1
        );
        // With no process, the answer cannot go out, and the request is gone from the panel.
        assert_eq!(
            client.reply(ID, "perm-1", "reject"),
            Err(STOPPED_SESSION.to_string())
        );
    }

    // A real conversation with Claude Code in WSL. Each run uses the plan limits of the user,
    // or costs money with API billing. Run it by hand: set LACUNA_TEST_FOLDER to a folder in WSL, then
    // `cargo test -- --ignored live_acp --nocapture`.
    #[test]
    #[ignore]
    fn live_acp() {
        let folder = std::env::var("LACUNA_TEST_FOLDER").expect("LACUNA_TEST_FOLDER");
        let settings = Settings {
            enabled: true,
            folder,
            ..Settings::default()
        };
        let client = Client::default();
        let wait = |session: &str, limit: u64| {
            for second in 0..limit {
                let now = client.conversation(session).unwrap();
                if second % 5 == 0 || now.status != "working" || !now.permissions.is_empty() {
                    println!(
                        "t={second}s status={} activity={:?} messages={} permissions={}",
                        now.status,
                        now.activity,
                        now.messages.len(),
                        now.permissions.len()
                    );
                }
                if now.status != "working" || !now.permissions.is_empty() {
                    return now;
                }
                thread::sleep(Duration::from_secs(1));
            }
            panic!("the agent did not stop");
        };
        // The agents come from a session that the first prompt then uses.
        let agents = client.agents(&settings, None).unwrap();
        println!(
            "agents: {:?}",
            agents.iter().map(|a| &a.id).collect::<Vec<_>>()
        );
        assert!(agents.iter().any(|agent| agent.id == DEFAULT_AGENT));
        let draft = client
            .state
            .lock()
            .unwrap()
            .session
            .as_ref()
            .unwrap()
            .id
            .clone();
        assert_eq!(client.conversation(&draft).unwrap_err(), SESSION_GONE);
        // Optional: the agent of the new session.
        let agent = std::env::var("LACUNA_TEST_AGENT").ok();
        let first = client
            .send(
                &settings,
                "This is a test from Lacuna. Reply with the single word ONE.",
                None,
                agent.as_deref(),
            )
            .unwrap();
        assert_eq!(first.session, draft);
        println!("session: {} message: {}", first.session, first.message);
        assert_eq!(
            client.send(&settings, "x", Some(&first.session), None),
            Err(BUSY.to_string())
        );
        let now = wait(&first.session, 120);
        println!("title={:?} error={:?}", now.title, now.error);
        assert_eq!(now.status, "done");
        assert!(now
            .messages
            .iter()
            .any(|m| m.role == "assistant" && m.text.contains("ONE")));
        assert_eq!(now.idle, "turn-1");

        // The second prompt goes to the same session.
        let second = client
            .send(
                &settings,
                "Now reply with the single word TWO.",
                Some(&first.session),
                None,
            )
            .unwrap();
        assert_eq!(second.session, first.session);
        let now = wait(&first.session, 120);
        assert!(now
            .messages
            .iter()
            .any(|m| m.role == "assistant" && m.text.contains("TWO")));
        assert_eq!(now.idle, "turn-2");
        // The agent program does not send the prompt again in a turn.
        assert_eq!(now.messages.iter().filter(|m| m.role == "user").count(), 2);
        println!("agent of the session: {:?}", now.agent);
        assert_eq!(now.agent, agent.clone().unwrap_or_default());

        // A change of the agent, and back.
        assert_eq!(
            client.set_agent(&first.session, "no-such-agent"),
            Err(NO_SUCH_AGENT.to_string())
        );
        if let Some(other) = agents.iter().find(|a| a.id != DEFAULT_AGENT) {
            client.set_agent(&first.session, &other.id).unwrap();
            assert_eq!(client.conversation(&first.session).unwrap().agent, other.id);
            client.set_agent(&first.session, DEFAULT_AGENT).unwrap();
            assert_eq!(client.conversation(&first.session).unwrap().agent, "");
        }

        // The list has the session. A new session, then a load of the old one.
        let rows = client.sessions().unwrap();
        println!("sessions: {}", rows.len());
        let row = rows.iter().find(|row| row.id == first.session).unwrap();
        assert!(row.updated > 1_700_000_000_000 && row.folder == settings.folder);
        client.open(&first.session).unwrap();
        assert_eq!(
            client.conversation(&first.session).unwrap().messages.len(),
            4
        );
        client.agents(&settings, None).unwrap();
        assert_eq!(
            client.conversation(&first.session).unwrap_err(),
            SESSION_GONE
        );
        assert_eq!(
            client.open("not-in-the-list"),
            Err(SESSION_GONE.to_string())
        );
        client.open(&first.session).unwrap();
        let loaded = client.conversation(&first.session).unwrap();
        println!(
            "loaded: status={} messages={:?}",
            loaded.status,
            loaded
                .messages
                .iter()
                .map(|m| (m.role, m.text.len()))
                .collect::<Vec<_>>()
        );
        assert_eq!(loaded.status, "done");
        assert_eq!(
            loaded.messages.iter().filter(|m| m.role == "user").count(),
            2
        );
        assert!(loaded
            .messages
            .iter()
            .any(|m| m.role == "assistant" && m.text.contains("TWO")));
        assert!(!client
            .agents(&settings, Some(&first.session))
            .unwrap()
            .is_empty());

        client.stop();
        assert_eq!(
            client.conversation(&first.session).unwrap_err(),
            SESSION_GONE
        );
    }
}
