//! Sends prompts to a session of OpenCode, which runs in WSL on the same computer, and reads
//! the conversation of that session.
//!
//! The service of OpenCode writes its address and its password into a file in WSL at each start.
//! This module reads that file and keeps the two values in memory while the program runs, or
//! until the user switches the function off. The password is not written to a file, not logged,
//! and not given to the page.

use std::{
    collections::{BTreeMap, HashMap},
    io::Read,
    os::windows::process::CommandExt,
    process::{Command, Stdio},
    sync::{mpsc, Mutex},
    thread,
    time::{Duration, Instant},
};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::harness::{Agent, Conversation, Kind, Message, Permission, Sent, SessionRow};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
// No quotes in this script: Windows and WSL do not agree on how to pass them.
const SERVICE_FILE_SCRIPT: &str = "cat ${XDG_STATE_HOME:-$HOME/.local/state}/opencode/service.json";
const WSL_LIMIT: Duration = Duration::from_secs(5);
const CONNECT_LIMIT: Duration = Duration::from_secs(2);
const REQUEST_LIMIT: Duration = Duration::from_secs(5);
const USER_NAME: &str = "opencode";
const MESSAGE_LIMIT: usize = 200;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub enabled: bool,
    // The folder in WSL in which a new session works, for example "/home/you/project".
    pub folder: String,
    // "provider/model". Empty means the default model of OpenCode.
    pub model: String,
    // The avatar looks that the user selected: the id of an agent and the number of its look.
    pub avatars: BTreeMap<String, u8>,
    // The harness. A file of an older version has no value, which means OpenCode.
    pub kind: Kind,
}

// The number of avatar looks. avatar.js has the same number.
pub const AVATAR_LOOKS: u8 = 12;
const AVATAR_COUNT: usize = 200;

impl Settings {
    // The settings with new values from the notes window. The avatar looks stay.
    pub fn changed(&self, enabled: bool, folder: &str, model: &str, kind: Kind) -> Settings {
        Settings {
            enabled,
            folder: folder.trim().to_string(),
            model: model.trim().to_string(),
            avatars: self.avatars.clone(),
            kind,
        }
    }

    // Keeps the look that the user selected for an agent.
    pub fn set_avatar(&mut self, agent: &str, look: u8) -> Result<(), String> {
        if !is_agent_id(agent) || look >= AVATAR_LOOKS {
            return Err("This avatar cannot be used.".into());
        }
        if self.avatars.len() >= AVATAR_COUNT && !self.avatars.contains_key(agent) {
            return Err("There are too many avatars.".into());
        }
        self.avatars.insert(agent.to_string(), look);
        Ok(())
    }

    pub fn validate(&self) -> Result<(), String> {
        if self.folder.is_empty() {
            if self.enabled {
                return Err("Give the folder first.".into());
            }
        } else if !self.folder.starts_with('/') {
            return Err(
                "The folder must be a full path in WSL, for example /home/you/project.".into(),
            );
        }
        // The model is a setting of OpenCode only.
        if self.kind == Kind::OpenCode {
            parse_model(&self.model)?;
        }
        Ok(())
    }
}

// The command is for the floating panel only, and only when the user switched the feature on.
pub fn check_caller(window: &str, settings: &Settings) -> Result<(), String> {
    if window != "panel" {
        return Err("This window cannot use the agent.".into());
    }
    if !settings.enabled {
        return Err("The agent is off in the settings.".into());
    }
    settings.validate()
}

// Splits "provider/model" at the first "/". A model name can contain more "/".
fn parse_model(text: &str) -> Result<Option<(&str, &str)>, String> {
    if text.is_empty() {
        return Ok(None);
    }
    match text.split_once('/') {
        Some((provider, model)) if !provider.is_empty() && !model.is_empty() => {
            Ok(Some((provider, model)))
        }
        _ => Err("The model must be provider/model, or empty for the default model.".into()),
    }
}

#[derive(Clone, Deserialize)]
pub struct Service {
    url: String,
    password: String,
}

// The password must go only to a service on this computer.
fn is_local_url(url: &str) -> bool {
    ["http://127.0.0.1:", "http://localhost:"]
        .iter()
        .any(|start| {
            url.strip_prefix(start).is_some_and(|port| {
                let port = port.strip_suffix('/').unwrap_or(port);
                !port.is_empty() && port.len() <= 5 && port.bytes().all(|b| b.is_ascii_digit())
            })
        })
}

fn parse_service(text: &str) -> Result<Service, String> {
    let service: Service = serde_json::from_str(text)
        .map_err(|_| "The service file of OpenCode cannot be read.".to_string())?;
    if !is_local_url(&service.url) {
        return Err("OpenCode does not run on this computer.".into());
    }
    Ok(service)
}

// The body of a new session. Without an agent, OpenCode uses its default agent.
fn session_body(settings: &Settings, agent: Option<&str>) -> Result<Value, String> {
    let mut body = json!({ "location": { "directory": settings.folder } });
    if let Some((provider, model)) = parse_model(&settings.model)? {
        body["model"] = json!({ "providerID": provider, "id": model });
    }
    if let Some(agent) = agent {
        if !is_agent_id(agent) {
            return Err(NO_SUCH_AGENT.into());
        }
        body["agent"] = json!(agent);
    }
    Ok(body)
}

// Makes a short text for the user from an error answer of the service.
fn error_text(status: u16, body: &str) -> String {
    if status == 401 {
        return "OpenCode refused the password.".into();
    }
    let body: Value = serde_json::from_str(body).unwrap_or(Value::Null);
    if body["_tag"] == "LocationNotFoundError" {
        return "The folder does not exist in WSL.".into();
    }
    match body["message"].as_str() {
        Some(message) if !message.is_empty() => message.chars().take(MESSAGE_LIMIT).collect(),
        _ => format!("OpenCode answered with the status {status}."),
    }
}

// Reads the service file through WSL. This blocks, so call it from a blocking task.
fn read_service_file() -> Result<String, String> {
    let mut child = Command::new("wsl.exe")
        .args(["-e", "sh", "-c", SERVICE_FILE_SCRIPT])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(|_| "WSL is not available.".to_string())?;

    // Read the output on a second thread, so that the read also has a time limit.
    let (sender, receiver) = mpsc::channel();
    if let Some(mut stdout) = child.stdout.take() {
        thread::spawn(move || {
            let mut text = String::new();
            let _ = stdout.read_to_string(&mut text);
            let _ = sender.send(text);
        });
    }

    let start = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if start.elapsed() < WSL_LIMIT => thread::sleep(Duration::from_millis(20)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err("WSL did not answer.".into());
            }
        }
    };
    if !status.success() {
        return Err("OpenCode is not running in WSL.".into());
    }
    receiver
        .recv_timeout(WSL_LIMIT)
        .map_err(|_| "WSL did not answer.".to_string())
}

const NO_ANSWER: &str = "OpenCode did not answer.";
const NOT_RUNNING: &str = "OpenCode is not running.";
const SESSION_GONE: &str = "The session is gone. Push +.";
// The largest number of items that OpenCode gives in one answer. Tool steps are items also.
const NO_SUCH_AGENT: &str = "OpenCode does not have this agent.";
const ITEM_LIMIT: usize = 200;
// The limits of the list of agents and of its texts.
pub(crate) const AGENT_COUNT: usize = 50;
const AGENT_ID_LIMIT: usize = 80;
pub(crate) const DESCRIPTION_LIMIT: usize = 200;
// A subagent can start a subagent. The search for the root session stops after this many steps.
const FAMILY_DEPTH: usize = 6;
// The limits for the text of a permission request.
const NAME_LIMIT: usize = 60;
const RESOURCE_LIMIT: usize = 300;
const RESOURCE_COUNT: usize = 20;
const SAVE_COUNT: usize = 5;
// The limits for the list of sessions.
const SESSION_COUNT: usize = 30;
const TITLE_LIMIT: usize = 80;
const MODEL_LIMIT: usize = 80;
const FOLDER_LIMIT: usize = 200;
// A request with more text or more lines than this cannot be permitted from the panel.
const TOTAL_LIMIT: usize = 1500;
const LINE_LIMIT: usize = 20;
// "ses_" or "per_" and a maximum of 60 characters.
const ID_LIMIT: usize = 64;

// The address and the password of the service, kept in memory between the calls. A poll each
// second must not start WSL each second. The values are not written to disk, and they are
// read again after a connection error or a refused password.
#[derive(Default)]
pub struct Connection {
    service: Mutex<Option<Service>>,
    // The sessions that were read: their parent, their agent and their folder. OpenCode does
    // not change the parent of a session, so the search for a parent uses this memory. The
    // session that shows is read each time, because its folder can change.
    sessions: Mutex<HashMap<String, SessionLink>>,
}

impl Connection {
    pub fn clear(&self) {
        *self.service.lock().unwrap() = None;
        self.sessions.lock().unwrap().clear();
    }

    async fn service(&self, fresh: bool) -> Result<Service, String> {
        if !fresh {
            if let Some(service) = self.service.lock().unwrap().clone() {
                return Ok(service);
            }
        }
        let raw = tauri::async_runtime::spawn_blocking(read_service_file)
            .await
            .map_err(|_| "WSL did not answer.".to_string())??;
        let service = parse_service(&raw)?;
        *self.service.lock().unwrap() = Some(service.clone());
        Ok(service)
    }
}

// Why a call failed. The text is for the user.
#[derive(Debug, PartialEq)]
enum Failure {
    // The request did not reach the service, so a second try is safe.
    Connect,
    // It is not known if the service got the request.
    Timeout,
    // The service answered with an error: the status and the body.
    Status(u16, String),
    Other(String),
}

impl Failure {
    fn text(&self) -> String {
        match self {
            Failure::Connect => NOT_RUNNING.into(),
            Failure::Timeout => NO_ANSWER.into(),
            Failure::Status(status, body) => error_text(*status, body),
            Failure::Other(text) => text.clone(),
        }
    }

    fn is_missing_session(&self) -> bool {
        matches!(self, Failure::Status(404, body) if body.contains("SessionNotFoundError"))
    }
}

// The error itself is not used in a text: it can contain the address.
fn request_failure(error: reqwest::Error) -> Failure {
    if error.is_timeout() {
        Failure::Timeout
    } else if error.is_connect() {
        Failure::Connect
    } else {
        Failure::Other(NOT_RUNNING.into())
    }
}

// No proxy and no redirect: the password must not go to a different address.
fn client() -> Result<reqwest::Client, Failure> {
    reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(CONNECT_LIMIT)
        .timeout(REQUEST_LIMIT)
        .build()
        .map_err(|_| Failure::Other("The connection cannot be made.".into()))
}

async fn request(
    service: &Service,
    method: reqwest::Method,
    path: &str,
    body: Option<&Value>,
) -> Result<Value, Failure> {
    let url = format!("{}{path}", service.url.trim_end_matches('/'));
    let mut request = client()?
        .request(method, url)
        .basic_auth(USER_NAME, Some(&service.password));
    if let Some(body) = body {
        request = request.json(body);
    }
    let response = request.send().await.map_err(request_failure)?;
    let status = response.status();
    let text = response.text().await.map_err(request_failure)?;
    if !status.is_success() {
        return Err(Failure::Status(status.as_u16(), text));
    }
    if text.is_empty() {
        return Ok(Value::Null);
    }
    serde_json::from_str(&text)
        .map_err(|_| Failure::Other("The answer of OpenCode cannot be read.".into()))
}

// One call to the service. After a connection error or a refused password, the address and
// the password are read again and the call runs one more time. These two errors mean that
// the service did not accept the request, so the second try cannot do the work two times.
async fn call(
    connection: &Connection,
    method: reqwest::Method,
    path: &str,
    body: Option<&Value>,
) -> Result<Value, Failure> {
    let service = connection.service(false).await.map_err(Failure::Other)?;
    match request(&service, method.clone(), path, body).await {
        Err(Failure::Connect) | Err(Failure::Status(401, _)) => {
            let service = connection.service(true).await.map_err(Failure::Other)?;
            request(&service, method, path, body).await
        }
        result => result,
    }
}

// A session id goes into the path of a request, so it must have only safe characters.
fn is_session_id(id: &str) -> bool {
    id.strip_prefix("ses_").is_some_and(|rest| {
        !rest.is_empty() && rest.len() <= 60 && rest.bytes().all(|b| b.is_ascii_alphanumeric())
    })
}

// An agent id goes into the body of a request and into the page.
pub(crate) fn is_agent_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= AGENT_ID_LIMIT
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_-./".contains(&b))
}

// Sends the text to the session, or to a new session if there is none.
pub async fn send(
    connection: &Connection,
    settings: &Settings,
    text: &str,
    session: Option<&str>,
    agent: Option<&str>,
) -> Result<Sent, String> {
    let (id, created) = match session {
        Some(id) if is_session_id(id) => (id.to_string(), false),
        Some(_) => return Err(SESSION_GONE.into()),
        None => {
            // Only an agent that the folder of the new session has.
            if let Some(agent) = agent {
                let known = agents(connection, settings, None).await?;
                if !known.iter().any(|item| item.id == agent) {
                    return Err(NO_SUCH_AGENT.into());
                }
            }
            let body = session_body(settings, agent)?;
            let answer = call(
                connection,
                reqwest::Method::POST,
                "/api/session",
                Some(&body),
            )
            .await
            .map_err(|failure| failure.text())?;
            let id = answer["data"]["id"]
                .as_str()
                .filter(|id| is_session_id(id))
                .ok_or("The answer of OpenCode cannot be read.")?
                .to_string();
            (id, true)
        }
    };

    let prompt = json!({ "text": text });
    let path = format!("/api/session/{id}/prompt");
    match call(connection, reqwest::Method::POST, &path, Some(&prompt)).await {
        Ok(answer) => Ok(Sent {
            session: id,
            message: answer["data"]["id"]
                .as_str()
                .unwrap_or_default()
                .to_string(),
        }),
        // After a time limit, it is not known if OpenCode got the prompt. The session stays,
        // and the user must look before a second send starts a second agent.
        Err(Failure::Timeout) => Err(format!(
            "{NO_ANSWER} Look in OpenCode before you send again."
        )),
        Err(failure) if !created && failure.is_missing_session() => Err(SESSION_GONE.into()),
        Err(failure) => {
            // Do not leave an empty session for each try that fails. A session that had a
            // conversation before this send is never deleted.
            if created {
                let path = format!("/api/session/{id}");
                let _ = call(connection, reqwest::Method::DELETE, &path, None).await;
            }
            Err(failure.text())
        }
    }
}

// A permission request that waits, with the session that owns it. The owner is the session
// of the subagent when a subagent asks. It does not go to the page.
struct Pending {
    owner: String,
    permission: Permission,
}

// What is known about a session.
#[derive(Clone, Debug, PartialEq)]
struct SessionLink {
    parent: Option<String>,
    agent: String,
    directory: String,
    // The id of the model of the session, without the provider.
    model: String,
}

// The answer to the question "is this session the root session or one of its subagent sessions?".
#[derive(Debug, PartialEq)]
enum Family {
    Yes,
    No,
    // This session must be read first.
    Unknown(String),
}

// Follows the parents of a session upward. A subagent can start a subagent, so the root can
// be some steps away.
fn family(sessions: &HashMap<String, SessionLink>, id: &str, root: &str) -> Family {
    let mut current = id.to_string();
    for _ in 0..=FAMILY_DEPTH {
        if current == root {
            return Family::Yes;
        }
        match sessions.get(&current) {
            None => return Family::Unknown(current),
            Some(link) => match &link.parent {
                None => return Family::No,
                Some(parent) => current = parent.clone(),
            },
        }
    }
    Family::No
}

fn cut(text: &str, limit: usize) -> String {
    text.chars().take(limit).collect()
}

// Makes the small form of a permission request for the page.
fn map_permission(request: &Value, agent: &str) -> Permission {
    let texts = |field: &str| -> Vec<String> {
        request[field]
            .as_array()
            .map(|list| {
                list.iter()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default()
    };
    let resources = texts("resources");
    let save = texts("save");
    let too_long = |text: &String| text.chars().count() > RESOURCE_LIMIT;
    // The user must be able to read the full request in the small panel before an answer.
    let characters: usize = resources.iter().map(|text| text.chars().count()).sum();
    let lines = resources.len()
        + resources
            .iter()
            .map(|text| text.matches('\n').count())
            .sum::<usize>();
    let complete = resources.len() <= RESOURCE_COUNT
        && save.len() <= SAVE_COUNT
        && !resources.iter().any(too_long)
        && !save.iter().any(too_long)
        && characters <= TOTAL_LIMIT
        && lines <= LINE_LIMIT;
    Permission {
        id: cut(request["id"].as_str().unwrap_or_default(), ID_LIMIT),
        action: cut(request["action"].as_str().unwrap_or_default(), NAME_LIMIT),
        resources: resources
            .iter()
            .take(RESOURCE_COUNT)
            .map(|text| cut(text, RESOURCE_LIMIT))
            .collect(),
        more: resources.len().saturating_sub(RESOURCE_COUNT),
        agent: cut(agent, NAME_LIMIT),
        save: save
            .iter()
            .take(SAVE_COUNT)
            .map(|text| cut(text, RESOURCE_LIMIT))
            .collect(),
        complete,
        always: true,
    }
}

// A permission id goes into the path of a request, so it must have only safe characters.
fn is_permission_id(id: &str) -> bool {
    id.strip_prefix("per_").is_some_and(|rest| {
        !rest.is_empty() && rest.len() <= 60 && rest.bytes().all(|b| b.is_ascii_alphanumeric())
    })
}

fn is_decision(decision: &str) -> bool {
    matches!(decision, "once" | "always" | "reject")
}

// Encodes a folder for the query of a request. Only letters, digits and "-._~/" stay.
fn encode_path(path: &str) -> String {
    let mut encoded = String::new();
    for byte in path.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~/".contains(&byte) {
            encoded.push(byte as char);
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    encoded
}

// The id of a model, without the provider, as a short text for the page.
fn model_text(model: &Value) -> String {
    cut(model["id"].as_str().unwrap_or_default().trim(), MODEL_LIMIT)
}

// Makes the small form for the page from the items of OpenCode, which come newest first.
fn map_conversation(items: &[Value], active: bool) -> Conversation {
    let mut messages = Vec::new();
    for item in items.iter().rev() {
        let id = item["id"].as_str().unwrap_or_default().to_string();
        match item["type"].as_str() {
            Some("user") => {
                let text = item["text"].as_str().unwrap_or_default().to_string();
                if !text.is_empty() {
                    messages.push(Message {
                        id,
                        role: "user",
                        text,
                    });
                }
            }
            Some("assistant") => {
                let text = item["content"]
                    .as_array()
                    .map(|parts| {
                        parts
                            .iter()
                            .filter(|part| part["type"] == "text")
                            .filter_map(|part| part["text"].as_str())
                            .filter(|text| !text.trim().is_empty())
                            .collect::<Vec<_>>()
                            .join("\n\n")
                    })
                    .unwrap_or_default();
                if !text.is_empty() {
                    messages.push(Message {
                        id,
                        role: "assistant",
                        text,
                    });
                }
            }
            _ => {}
        }
    }

    // The newest assistant item has the tool that runs now.
    let activity = items
        .iter()
        .find(|item| item["type"] == "assistant")
        .and_then(|item| item["content"].as_array())
        .and_then(|parts| {
            parts.iter().rev().find(|part| {
                part["type"] == "tool"
                    && !matches!(
                        part["state"]["status"].as_str(),
                        Some("completed" | "error")
                    )
            })
        })
        .and_then(|part| part["name"].as_str())
        .filter(|_| active)
        .unwrap_or_default()
        .to_string();

    // The newest answer has the model that the session used last: an agent can have a model
    // of its own.
    let model = items
        .iter()
        .find(|item| item["type"] == "assistant")
        .map(|item| model_text(&item["model"]))
        .unwrap_or_default();

    let newest_idle = items.iter().find(|item| item["type"] == "idle");
    let idle = newest_idle
        .and_then(|item| item["id"].as_str())
        .unwrap_or_default()
        .to_string();
    let outcome = newest_idle.and_then(|item| item["outcome"].as_str());

    let (status, error) = if active {
        ("working", String::new())
    } else {
        match outcome {
            None | Some("succeeded") => ("done", String::new()),
            Some("interrupted") => ("failed", "The agent was stopped.".to_string()),
            Some(_) => {
                let message = newest_idle
                    .and_then(|item| item["error"]["message"].as_str())
                    .filter(|message| !message.is_empty())
                    .unwrap_or("The agent stopped with an error.");
                ("failed", message.chars().take(MESSAGE_LIMIT).collect())
            }
        }
    };

    Conversation {
        messages,
        status,
        activity,
        idle,
        error,
        permissions: Vec::new(),
        subagents: false,
        title: String::new(),
        folder: String::new(),
        agent: String::new(),
        model,
    }
}

// Reads a session, or takes it from the memory.
async fn session_link(connection: &Connection, id: &str) -> Result<SessionLink, Failure> {
    if let Some(link) = connection.sessions.lock().unwrap().get(id) {
        return Ok(link.clone());
    }
    read_session(connection, id).await.map(|(link, _)| link)
}

// Reads a session from OpenCode and puts it into the memory. Returns the session and its title.
// The folder of a session can change, so the session that shows is read with this function.
async fn read_session(connection: &Connection, id: &str) -> Result<(SessionLink, String), Failure> {
    let path = format!("/api/session/{id}");
    let answer = call(connection, reqwest::Method::GET, &path, None).await?;
    let data = &answer["data"];
    // Only an answer that is this session is kept: a wrong entry would stay in the memory.
    if data["id"].as_str() != Some(id) {
        return Err(Failure::Other(
            "The answer of OpenCode cannot be read.".into(),
        ));
    }
    let link = SessionLink {
        parent: data["parentID"]
            .as_str()
            .filter(|parent| is_session_id(parent))
            .map(str::to_string),
        agent: data["agent"].as_str().unwrap_or_default().to_string(),
        directory: data["location"]["directory"]
            .as_str()
            .unwrap_or_default()
            .to_string(),
        model: model_text(&data["model"]),
    };
    connection
        .sessions
        .lock()
        .unwrap()
        .insert(id.to_string(), link.clone());
    Ok((link, session_title(data)))
}

fn session_title(session: &Value) -> String {
    match session["title"].as_str().map(str::trim) {
        Some(title) if !title.is_empty() => cut(title, TITLE_LIMIT),
        _ => "Untitled".to_string(),
    }
}

// Makes the rows for the page from the sessions of OpenCode. The order stays.
fn map_sessions(items: &[Value], active: &[String]) -> Vec<SessionRow> {
    items
        .iter()
        .filter_map(|item| {
            let id = item["id"].as_str().filter(|id| is_session_id(id))?;
            Some(SessionRow {
                id: id.to_string(),
                title: session_title(item),
                folder: cut(
                    item["location"]["directory"].as_str().unwrap_or_default(),
                    FOLDER_LIMIT,
                ),
                updated: item["time"]["updated"].as_f64().unwrap_or_default() as u64,
                active: active.iter().any(|root| root == id),
            })
        })
        .collect()
}

// The root session of a session: the session itself, or the first parent that has no parent.
async fn root_of(connection: &Connection, id: &str) -> Option<String> {
    let mut current = id.to_string();
    for _ in 0..=FAMILY_DEPTH {
        if !is_session_id(&current) {
            return None;
        }
        match session_link(connection, &current).await.ok()?.parent {
            None => return Some(current),
            Some(parent) => current = parent,
        }
    }
    None
}

// The newest sessions of all folders, without the sessions of subagents.
pub async fn sessions(connection: &Connection) -> Result<Vec<SessionRow>, String> {
    let path =
        format!("/api/session?parentID=null&archived=false&order=desc&limit={SESSION_COUNT}");
    let list = call(connection, reqwest::Method::GET, &path, None)
        .await
        .map_err(|failure| failure.text())?;
    let active = call(
        connection,
        reqwest::Method::GET,
        "/api/session/active",
        None,
    )
    .await
    .map_err(|failure| failure.text())?;
    // A subagent that works makes its root session active.
    let mut roots = Vec::new();
    for id in active["data"]
        .as_object()
        .into_iter()
        .flat_map(|map| map.keys())
    {
        if let Some(root) = root_of(connection, id).await {
            roots.push(root);
        }
    }
    Ok(map_sessions(
        list["data"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default(),
        &roots,
    ))
}

// Says if the session is the root session or one of its subagent sessions. A session that
// cannot be read is not in the family: an error here must not stop the conversation.
async fn in_family(connection: &Connection, id: &str, root: &str) -> bool {
    if !is_session_id(id) {
        return false;
    }
    for _ in 0..=FAMILY_DEPTH {
        let answer = family(&connection.sessions.lock().unwrap(), id, root);
        match answer {
            Family::Yes => return true,
            Family::No => return false,
            Family::Unknown(unknown) => {
                if session_link(connection, &unknown).await.is_err() {
                    return false;
                }
            }
        }
    }
    false
}

// The permission requests of the session and of its subagent sessions that wait for an answer.
async fn pending_permissions(
    connection: &Connection,
    session: &str,
    folder: &str,
) -> Result<Vec<Pending>, Failure> {
    let path = format!(
        "/api/permission/request?location[directory]={}",
        encode_path(folder)
    );
    let answer = call(connection, reqwest::Method::GET, &path, None).await?;
    let mut pending = Vec::new();
    for request in answer["data"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
    {
        let owner = request["sessionID"].as_str().unwrap_or_default();
        if !in_family(connection, owner, session).await {
            continue;
        }
        let agent = if owner == session {
            String::new()
        } else {
            session_link(connection, owner)
                .await
                .map(|link| link.agent)
                .unwrap_or_default()
        };
        pending.push(Pending {
            owner: owner.to_string(),
            permission: map_permission(request, &agent),
        });
    }
    Ok(pending)
}

const REQUEST_GONE: &str = "The request is not there any more.";

// Answers a permission request of the session or of one of its subagent sessions.
// The page gives the session of the panel, not the owner of the request: the owner comes from
// the list of OpenCode, so that a request of a different conversation cannot be answered.
pub async fn reply(
    connection: &Connection,
    session: &str,
    request: &str,
    decision: &str,
) -> Result<(), String> {
    if !is_session_id(session) {
        return Err(SESSION_GONE.into());
    }
    if !is_permission_id(request) || !is_decision(decision) {
        return Err(REQUEST_GONE.into());
    }
    let folder = match session_link(connection, session).await {
        Ok(link) => link.directory,
        Err(failure) if failure.is_missing_session() => return Err(SESSION_GONE.into()),
        Err(failure) => return Err(failure.text()),
    };
    let pending = pending_permissions(connection, session, &folder)
        .await
        .map_err(|failure| failure.text())?;
    let Some(found) = pending.iter().find(|item| item.permission.id == request) else {
        return Err(REQUEST_GONE.into());
    };
    if !found.permission.complete && decision != "reject" {
        return Err("The request is too long to show. Answer in OpenCode.".into());
    }
    let path = format!("/api/session/{}/permission/{request}/reply", found.owner);
    let body = json!({ "decision": decision });
    match call(connection, reqwest::Method::POST, &path, Some(&body)).await {
        Ok(_) => Ok(()),
        // It is not known if OpenCode got the answer.
        Err(Failure::Timeout) => Err(format!("{NO_ANSWER} Look in OpenCode.")),
        Err(Failure::Status(404, _)) => Err(REQUEST_GONE.into()),
        Err(failure) => Err(failure.text()),
    }
}

// Reads the conversation of a session.
pub async fn conversation(connection: &Connection, session: &str) -> Result<Conversation, String> {
    if !is_session_id(session) {
        return Err(SESSION_GONE.into());
    }
    // The reads are not one snapshot. The active list comes first and the messages come last:
    // if the agent stops between the reads, the result says "working" one time too many, and
    // the next read corrects it. The other order would say "done" without the last text.
    let active = call(
        connection,
        reqwest::Method::GET,
        "/api/session/active",
        None,
    )
    .await
    .map_err(|failure| failure.text())?;
    let active = active["data"].as_object().cloned().unwrap_or_default();

    // The session is read each time: its folder and its title can change.
    let (folder, agent, model, title) = match read_session(connection, session).await {
        Ok((link, title)) => (link.directory, link.agent, link.model, title),
        Err(failure) if failure.is_missing_session() => return Err(SESSION_GONE.into()),
        Err(failure) => return Err(failure.text()),
    };
    // A failure here gives no requests: the conversation must show also without this part.
    let permissions = pending_permissions(connection, session, &folder)
        .await
        .map(|pending| pending.into_iter().map(|item| item.permission).collect())
        .unwrap_or_default();
    let mut subagents = false;
    for id in active.keys().filter(|id| id.as_str() != session) {
        if in_family(connection, id, session).await {
            subagents = true;
            break;
        }
    }

    let path = format!("/api/session/{session}/message?limit={ITEM_LIMIT}");
    let items = match call(connection, reqwest::Method::GET, &path, None).await {
        Ok(answer) => answer,
        Err(failure) if failure.is_missing_session() => return Err(SESSION_GONE.into()),
        Err(failure) => return Err(failure.text()),
    };
    let mut conversation = map_conversation(
        items["data"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default(),
        active.contains_key(session),
    );
    conversation.permissions = permissions;
    conversation.subagents = subagents;
    conversation.title = title;
    // The model of the newest answer is the one that was used. A session with no answer
    // has only the model that it will use.
    if conversation.model.is_empty() {
        conversation.model = model;
    }
    conversation.folder = cut(&folder, FOLDER_LIMIT);
    conversation.agent = if is_agent_id(&agent) {
        agent
    } else {
        String::new()
    };
    Ok(conversation)
}

// Keeps the agents that can have a session of their own: not the hidden agents of OpenCode,
// and not the agents that work only as subagents. The order of the service stays.
fn map_agents(items: &[Value]) -> Vec<Agent> {
    items
        .iter()
        .filter(|item| item["hidden"].as_bool() != Some(true))
        .filter(|item| matches!(item["mode"].as_str(), Some("primary" | "all")))
        .filter_map(|item| {
            let id = item["id"].as_str().filter(|id| is_agent_id(id))?;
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
        .collect()
}

// Reads the agents of the folder of the session, or of the folder of the settings if there
// is no session. A folder can have agents of its own.
pub async fn agents(
    connection: &Connection,
    settings: &Settings,
    session: Option<&str>,
) -> Result<Vec<Agent>, String> {
    let folder = match session {
        Some(id) if is_session_id(id) => match read_session(connection, id).await {
            Ok((link, _)) if link.directory.starts_with('/') => link.directory,
            Ok(_) => settings.folder.clone(),
            Err(failure) if failure.is_missing_session() => return Err(SESSION_GONE.into()),
            Err(failure) => return Err(failure.text()),
        },
        Some(_) => return Err(SESSION_GONE.into()),
        None => settings.folder.clone(),
    };
    let path = format!("/api/agent?location[directory]={}", encode_path(&folder));
    let answer = call(connection, reqwest::Method::GET, &path, None)
        .await
        .map_err(|failure| failure.text())?;
    Ok(map_agents(
        answer["data"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default(),
    ))
}

// Changes the agent of a session. OpenCode uses the new agent from its next model call on.
pub async fn set_agent(
    connection: &Connection,
    settings: &Settings,
    session: &str,
    agent: &str,
) -> Result<(), String> {
    // Only an agent that the session can have now: the page got its list some time before.
    let known = agents(connection, settings, Some(session)).await?;
    if !known.iter().any(|item| item.id == agent) {
        return Err(NO_SUCH_AGENT.into());
    }
    let path = format!("/api/session/{session}/agent");
    let body = json!({ "agent": agent });
    match call(connection, reqwest::Method::POST, &path, Some(&body)).await {
        Ok(_) => Ok(()),
        Err(failure) if failure.is_missing_session() => Err(SESSION_GONE.into()),
        Err(failure) => Err(failure.text()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings(enabled: bool, folder: &str, model: &str) -> Settings {
        Settings {
            enabled,
            folder: folder.into(),
            model: model.into(),
            avatars: BTreeMap::new(),
            kind: Kind::OpenCode,
        }
    }

    #[test]
    fn the_model_is_checked_only_for_opencode() {
        let mut settings = settings(true, "/p", "no-slash");
        assert!(settings.validate().is_err());
        settings.kind = Kind::ClaudeCode;
        assert_eq!(settings.validate(), Ok(()));
        // The folder rule is the same.
        settings.folder = "relative".into();
        assert!(settings.validate().is_err());
    }

    #[test]
    fn the_kind_has_fixed_names_in_the_file() {
        let old: Settings =
            serde_json::from_str(r#"{ "enabled": true, "folder": "/p", "model": "" }"#).unwrap();
        assert_eq!(old.kind, Kind::OpenCode);
        let new: Settings = serde_json::from_str(r#"{ "kind": "claude-code" }"#).unwrap();
        assert_eq!(new.kind, Kind::ClaudeCode);
        assert_eq!(serde_json::to_value(Kind::OpenCode).unwrap(), "opencode");
        assert!(serde_json::from_str::<Settings>(r#"{ "kind": "other" }"#).is_err());
        assert_eq!(Kind::OpenCode.features().default_agent, "build");
        assert_eq!(Kind::ClaudeCode.features().default_agent, "default");
        assert!(Kind::ClaudeCode.features().sessions && Kind::ClaudeCode.features().agents);
    }

    #[test]
    fn a_change_of_the_settings_keeps_the_avatars() {
        let mut old = settings(true, "/p", "");
        old.set_avatar("plan", 3).unwrap();
        let new = old.changed(false, " /q ", " a/b ", Kind::ClaudeCode);
        assert_eq!(new.kind, Kind::ClaudeCode);
        assert_eq!(
            (new.enabled, new.folder.as_str(), new.model.as_str()),
            (false, "/q", "a/b")
        );
        assert_eq!(new.avatars.get("plan"), Some(&3));
    }

    #[test]
    fn an_avatar_needs_an_agent_id_and_a_look_that_exists() {
        let mut settings = settings(true, "/p", "");
        assert!(settings.set_avatar("plan", AVATAR_LOOKS - 1).is_ok());
        assert!(settings.set_avatar("plan", AVATAR_LOOKS).is_err());
        assert!(settings.set_avatar("a b", 0).is_err());
        assert_eq!(settings.avatars.len(), 1);
        for index in 1..AVATAR_COUNT {
            settings.set_avatar(&format!("agent-{index}"), 0).unwrap();
        }
        assert!(settings.set_avatar("one-more", 0).is_err());
        // An agent that has a look can change it also when the list is full.
        assert!(settings.set_avatar("plan", 1).is_ok());
        assert_eq!(settings.avatars.len(), AVATAR_COUNT);
    }

    #[test]
    fn settings_from_an_older_version_have_no_avatars() {
        let old: Settings =
            serde_json::from_str(r#"{ "enabled": true, "folder": "/p", "model": "" }"#).unwrap();
        assert!(old.enabled && old.avatars.is_empty());
    }

    #[test]
    fn the_default_settings_are_off_and_valid() {
        let default = Settings::default();
        assert!(!default.enabled);
        assert_eq!(default.validate(), Ok(()));
    }

    #[test]
    fn the_folder_must_be_a_full_path() {
        assert!(settings(true, "", "").validate().is_err());
        assert!(settings(true, "project", "").validate().is_err());
        assert!(settings(false, "C:\\project", "").validate().is_err());
        assert_eq!(settings(true, "/home/you/project", "").validate(), Ok(()));
        assert_eq!(settings(false, "/home/you/project", "").validate(), Ok(()));
    }

    #[test]
    fn the_model_is_split_at_the_first_slash() {
        assert_eq!(parse_model(""), Ok(None));
        assert_eq!(
            parse_model("anthropic/claude"),
            Ok(Some(("anthropic", "claude")))
        );
        assert_eq!(
            parse_model("openrouter/anthropic/claude"),
            Ok(Some(("openrouter", "anthropic/claude")))
        );
        for text in ["claude", "/claude", "anthropic/"] {
            assert!(parse_model(text).is_err(), "{text}");
            assert!(settings(true, "/p", text).validate().is_err(), "{text}");
        }
    }

    #[test]
    fn only_the_panel_can_send_and_only_when_the_feature_is_on() {
        let on = settings(true, "/home/you/project", "");
        assert_eq!(check_caller("panel", &on), Ok(()));
        assert!(check_caller("main", &on).is_err());
        assert!(check_caller("panel", &settings(false, "/home/you/project", "")).is_err());
        assert!(check_caller("panel", &Settings::default()).is_err());
    }

    #[test]
    fn the_password_goes_only_to_this_computer() {
        for url in [
            "http://127.0.0.1:49374",
            "http://localhost:8080",
            "http://127.0.0.1:1/",
        ] {
            assert!(is_local_url(url), "{url}");
        }
        for url in [
            "https://127.0.0.1:49374",
            "http://127.0.0.1",
            "http://127.0.0.1:",
            "http://127.0.0.1:49374/path",
            "http://127.0.0.1:49374@example.com",
            "http://127.0.0.1.example.com:80",
            "http://example.com:80",
            "http://192.168.1.5:49374",
            "",
        ] {
            assert!(!is_local_url(url), "{url}");
        }
    }

    #[test]
    fn the_service_file_gives_the_address_and_the_password() {
        let text = r#"{"id":"x","version":"2.4.5","url":"http://127.0.0.1:49374","pid":1,"password":"secret"}"#;
        let service = parse_service(text).unwrap();
        assert_eq!(service.url, "http://127.0.0.1:49374");
        assert_eq!(service.password, "secret");
        assert!(parse_service("").is_err());
        assert!(parse_service(r#"{"url":"http://127.0.0.1:1"}"#).is_err());
        assert!(parse_service(r#"{"url":"http://example.com:80","password":"secret"}"#).is_err());
    }

    #[test]
    fn the_session_body_has_the_folder_and_an_optional_model() {
        assert_eq!(
            session_body(&settings(true, "/home/you/project", ""), None).unwrap(),
            json!({ "location": { "directory": "/home/you/project" } })
        );
        assert_eq!(
            session_body(&settings(true, "/p", "amazon-bedrock/model-1"), None).unwrap(),
            json!({
                "location": { "directory": "/p" },
                "model": { "providerID": "amazon-bedrock", "id": "model-1" }
            })
        );
    }

    #[test]
    fn the_session_body_has_an_optional_agent() {
        assert_eq!(
            session_body(&settings(true, "/p", ""), Some("plan")).unwrap(),
            json!({ "location": { "directory": "/p" }, "agent": "plan" })
        );
        assert!(session_body(&settings(true, "/p", ""), Some("a b")).is_err());
    }

    #[test]
    fn an_agent_id_has_only_safe_characters() {
        for id in ["build", "Bed_suka", "team/review-1.2", &"a".repeat(80)] {
            assert!(is_agent_id(id), "{id}");
        }
        for id in ["", "a b", "a\"b", "a?b", "<b>", "é", &"a".repeat(81)] {
            assert!(!is_agent_id(id), "{id}");
        }
    }

    #[test]
    fn the_agents_that_can_have_a_session_are_kept_in_order() {
        let items = json!([
            { "id": "build", "name": "Build", "description": " The default agent. ", "mode": "primary", "hidden": false },
            { "id": "explore", "name": "Explore", "mode": "subagent", "hidden": false },
            { "id": "title", "name": "Title", "mode": "primary", "hidden": true },
            { "id": "my_agent", "name": "", "mode": "all" },
            { "id": "bad id", "name": "Bad", "mode": "all" },
            { "id": "no-mode", "name": "No mode" },
            { "id": "long", "name": "n".repeat(100), "description": "d".repeat(300), "mode": "all" }
        ]);
        let agents = map_agents(items.as_array().unwrap());
        let ids: Vec<&str> = agents.iter().map(|agent| agent.id.as_str()).collect();
        assert_eq!(ids, ["build", "my_agent", "long"]);
        assert_eq!(agents[0].name, "Build");
        assert_eq!(agents[0].description, "The default agent.");
        // An agent with no name shows its id.
        assert_eq!(agents[1].name, "my_agent");
        assert_eq!(agents[2].name.len(), NAME_LIMIT);
        assert_eq!(agents[2].description.len(), DESCRIPTION_LIMIT);
    }

    // Reads the agents of a folder. Run it by hand: set LACUNA_TEST_FOLDER to a folder in WSL,
    // then `cargo test -- --ignored live_agents --nocapture`.
    #[test]
    #[ignore]
    fn live_agents() {
        let folder = std::env::var("LACUNA_TEST_FOLDER").expect("LACUNA_TEST_FOLDER");
        let connection = Connection::default();
        let list =
            tauri::async_runtime::block_on(agents(&connection, &settings(true, &folder, ""), None))
                .unwrap();
        for agent in &list {
            println!("{} | {} | {}", agent.id, agent.name, agent.description);
        }
        assert!(!list.is_empty());
    }

    // Changes the agent of a session that exists, and reads it back. Run it by hand: set
    // LACUNA_TEST_SESSION and LACUNA_TEST_AGENT, then
    // `cargo test -- --ignored live_set_agent --nocapture`.
    #[test]
    #[ignore]
    fn live_set_agent() {
        let session = std::env::var("LACUNA_TEST_SESSION").expect("LACUNA_TEST_SESSION");
        let agent = std::env::var("LACUNA_TEST_AGENT").expect("LACUNA_TEST_AGENT");
        let connection = Connection::default();
        tauri::async_runtime::block_on(async {
            let settings = settings(true, "/", "");
            set_agent(&connection, &settings, &session, &agent)
                .await
                .unwrap();
            let now = conversation(&connection, &session).await.unwrap();
            println!("agent={:?}", now.agent);
            assert_eq!(now.agent, agent);
            assert_eq!(
                set_agent(&connection, &settings, &session, "no-such-agent").await,
                Err(NO_SUCH_AGENT.to_string())
            );
        });
    }

    #[test]
    fn error_answers_become_short_texts() {
        assert_eq!(error_text(401, ""), "OpenCode refused the password.");
        assert_eq!(
            error_text(
                404,
                r#"{"_tag":"LocationNotFoundError","message":"Location not found: /x"}"#
            ),
            "The folder does not exist in WSL."
        );
        assert_eq!(
            error_text(500, r#"{"_tag":"UnknownError","message":"Server failed."}"#),
            "Server failed."
        );
        assert_eq!(
            error_text(502, "not json"),
            "OpenCode answered with the status 502."
        );
        let long = format!(r#"{{"message":"{}"}}"#, "a".repeat(500));
        assert_eq!(error_text(500, &long).chars().count(), MESSAGE_LIMIT);
    }

    #[test]
    fn a_session_id_has_only_safe_characters() {
        for id in ["ses_dadf0d0d9ffehEokvUVdkzvdpD", "ses_1"] {
            assert!(is_session_id(id), "{id}");
        }
        for id in [
            "",
            "ses_",
            "ses",
            "msg_123",
            "ses_a/b",
            "ses_a?x=1",
            "ses_a b",
            "../ses_a",
            "ses_ä",
        ] {
            assert!(!is_session_id(id), "{id}");
        }
        assert!(!is_session_id(&format!("ses_{}", "a".repeat(61))));
    }

    fn user(id: &str, text: &str) -> Value {
        json!({ "id": id, "type": "user", "text": text })
    }

    fn assistant(id: &str, parts: Value) -> Value {
        json!({ "id": id, "type": "assistant", "content": parts })
    }

    fn text(text: &str) -> Value {
        json!({ "type": "text", "text": text })
    }

    fn tool(name: &str, status: &str) -> Value {
        json!({ "type": "tool", "name": name, "state": { "status": status } })
    }

    fn idle(id: &str, outcome: &str) -> Value {
        json!({ "id": id, "type": "idle", "outcome": outcome })
    }

    #[test]
    fn the_conversation_has_the_text_messages_oldest_first() {
        // OpenCode gives the items newest first.
        let items = [
            idle("i2", "succeeded"),
            assistant(
                "a2",
                json!([{ "type": "reasoning" }, text("part one"), text("part two")]),
            ),
            assistant("a1", json!([tool("shell", "completed")])),
            json!({ "id": "s1", "type": "system", "text": "date" }),
            user("u1", "question"),
        ];
        let conversation = map_conversation(&items, false);
        assert_eq!(
            conversation.messages,
            vec![
                Message {
                    id: "u1".into(),
                    role: "user",
                    text: "question".into()
                },
                Message {
                    id: "a2".into(),
                    role: "assistant",
                    text: "part one\n\npart two".into()
                },
            ]
        );
        assert_eq!(conversation.status, "done");
        assert_eq!(conversation.idle, "i2");
        assert_eq!(conversation.activity, "");
        assert_eq!(conversation.error, "");
    }

    #[test]
    fn the_model_is_the_one_of_the_newest_answer() {
        let answer = |id: &str, model: Value| json!({ "id": id, "type": "assistant", "content": [], "model": model });
        // The items come newest first.
        let items = [
            answer(
                "a2",
                json!({ "id": " global.openai.gpt-6.3 ", "providerID": "amazon-bedrock" }),
            ),
            user("u2", "second"),
            answer(
                "a1",
                json!({ "id": "claude-fable-5-2", "providerID": "amazon-bedrock" }),
            ),
            user("u1", "first"),
        ];
        assert_eq!(
            map_conversation(&items, false).model,
            "global.openai.gpt-6.3"
        );
        assert_eq!(
            map_conversation(&items[2..], false).model,
            "claude-fable-5-2"
        );
        // No answer yet, an answer with no model, and a long id.
        assert_eq!(map_conversation(&items[3..], true).model, "");
        assert_eq!(
            map_conversation(&[answer("a", json!(null))], false).model,
            ""
        );
        let long = answer("a", json!({ "id": "m".repeat(200) }));
        assert_eq!(map_conversation(&[long], false).model.len(), MODEL_LIMIT);
        assert_eq!(model_text(&json!({ "id": "x", "providerID": "p" })), "x");
    }

    #[test]
    fn a_session_that_runs_is_working_and_shows_its_tool() {
        let items = [
            assistant(
                "a1",
                json!([
                    text("I look at the files."),
                    tool("read", "completed"),
                    tool("shell", "running")
                ]),
            ),
            user("u1", "question"),
            idle("i1", "succeeded"),
        ];
        let conversation = map_conversation(&items, true);
        assert_eq!(conversation.status, "working");
        assert_eq!(conversation.activity, "shell");
        // The idle item is from the turn before, so the page can see that this turn did not end.
        assert_eq!(conversation.idle, "i1");
        // A tool that is not complete in a session that does not run is not an activity.
        assert_eq!(map_conversation(&items, false).activity, "");
    }

    #[test]
    fn the_status_follows_the_newest_idle_item() {
        assert_eq!(map_conversation(&[], false).status, "done");
        assert_eq!(map_conversation(&[], true).status, "working");
        let stopped =
            map_conversation(&[idle("i2", "interrupted"), idle("i1", "succeeded")], false);
        assert_eq!(
            (stopped.status, stopped.error.as_str()),
            ("failed", "The agent was stopped.")
        );
        let mut failed = idle("i1", "failed");
        failed["error"] = json!({ "message": "The model refused the request." });
        let failed = map_conversation(&[failed], false);
        assert_eq!(
            (failed.status, failed.error.as_str()),
            ("failed", "The model refused the request.")
        );
        let no_reason = map_conversation(&[idle("i1", "failed")], false);
        assert_eq!(no_reason.error, "The agent stopped with an error.");
    }

    #[test]
    fn many_tool_steps_do_not_make_empty_messages() {
        let mut items: Vec<Value> = (0..ITEM_LIMIT - 1)
            .map(|n| assistant(&format!("a{n}"), json!([tool("shell", "completed")])))
            .collect();
        items.push(user("u1", "do much work"));
        let conversation = map_conversation(&items, true);
        assert_eq!(conversation.messages.len(), 1);
        assert_eq!(conversation.messages[0].text, "do much work");
    }

    #[test]
    fn only_a_missing_session_is_reported_as_gone() {
        let gone = Failure::Status(
            404,
            r#"{"_tag":"SessionNotFoundError","message":"x"}"#.into(),
        );
        assert!(gone.is_missing_session());
        let folder = Failure::Status(
            404,
            r#"{"_tag":"LocationNotFoundError","message":"x"}"#.into(),
        );
        assert!(!folder.is_missing_session());
        assert_eq!(folder.text(), "The folder does not exist in WSL.");
        assert_eq!(Failure::Connect.text(), NOT_RUNNING);
        assert_eq!(Failure::Timeout.text(), NO_ANSWER);
    }

    #[test]
    fn the_connection_forgets_the_password_when_it_is_cleared() {
        let connection = Connection::default();
        *connection.service.lock().unwrap() = Some(Service {
            url: "http://127.0.0.1:1".into(),
            password: "secret".into(),
        });
        connection
            .sessions
            .lock()
            .unwrap()
            .insert("ses_a".into(), link(None, "", "/p"));
        connection.clear();
        assert!(connection.service.lock().unwrap().is_none());
        assert!(connection.sessions.lock().unwrap().is_empty());
    }

    fn link(parent: Option<&str>, agent: &str, directory: &str) -> SessionLink {
        SessionLink {
            parent: parent.map(str::to_string),
            agent: agent.into(),
            directory: directory.into(),
            model: String::new(),
        }
    }

    #[test]
    fn a_session_is_in_the_family_of_its_parents() {
        let mut sessions = HashMap::new();
        sessions.insert("ses_root".to_string(), link(None, "", "/p"));
        sessions.insert(
            "ses_child".to_string(),
            link(Some("ses_root"), "suka", "/p"),
        );
        sessions.insert(
            "ses_grand".to_string(),
            link(Some("ses_child"), "sulize", "/p"),
        );
        sessions.insert("ses_other".to_string(), link(None, "", "/p"));
        sessions.insert(
            "ses_otherchild".to_string(),
            link(Some("ses_other"), "x", "/p"),
        );
        sessions.insert(
            "ses_orphan".to_string(),
            link(Some("ses_notread"), "x", "/p"),
        );

        assert_eq!(family(&sessions, "ses_root", "ses_root"), Family::Yes);
        assert_eq!(family(&sessions, "ses_child", "ses_root"), Family::Yes);
        assert_eq!(family(&sessions, "ses_grand", "ses_root"), Family::Yes);
        assert_eq!(family(&sessions, "ses_other", "ses_root"), Family::No);
        assert_eq!(family(&sessions, "ses_otherchild", "ses_root"), Family::No);
        // The parent is not the child of its child.
        assert_eq!(family(&sessions, "ses_root", "ses_child"), Family::No);
        assert_eq!(
            family(&sessions, "ses_new", "ses_root"),
            Family::Unknown("ses_new".into())
        );
        assert_eq!(
            family(&sessions, "ses_orphan", "ses_root"),
            Family::Unknown("ses_notread".into())
        );
    }

    #[test]
    fn the_family_search_stops_in_a_loop_and_in_a_long_chain() {
        let mut sessions = HashMap::new();
        sessions.insert("ses_a".to_string(), link(Some("ses_b"), "", "/p"));
        sessions.insert("ses_b".to_string(), link(Some("ses_a"), "", "/p"));
        assert_eq!(family(&sessions, "ses_a", "ses_root"), Family::No);

        let mut chain = HashMap::new();
        for n in 0..FAMILY_DEPTH + 3 {
            let parent = if n == 0 {
                "ses_root".to_string()
            } else {
                format!("ses_{}", n - 1)
            };
            chain.insert(format!("ses_{n}"), link(Some(&parent), "", "/p"));
        }
        assert_eq!(
            family(&chain, &format!("ses_{}", FAMILY_DEPTH - 1), "ses_root"),
            Family::Yes
        );
        assert_eq!(
            family(&chain, &format!("ses_{}", FAMILY_DEPTH + 2), "ses_root"),
            Family::No
        );
    }

    #[test]
    fn a_permission_request_becomes_a_short_form() {
        let request = json!({
            "id": "per_1",
            "sessionID": "ses_child",
            "action": "shell",
            "resources": ["cat MEMORY.md 2>/dev/null", "echo \"NO_MEMORY\""],
            "save": ["cat *"],
            "metadata": { "secret": "not for the page" }
        });
        assert_eq!(
            map_permission(&request, "Bed_suka"),
            Permission {
                id: "per_1".into(),
                action: "shell".into(),
                resources: vec![
                    "cat MEMORY.md 2>/dev/null".into(),
                    "echo \"NO_MEMORY\"".into()
                ],
                more: 0,
                agent: "Bed_suka".into(),
                save: vec!["cat *".into()],
                complete: true,
                always: true,
            }
        );
    }

    #[test]
    fn a_request_that_was_cut_is_not_complete() {
        let complete = |request: Value| map_permission(&request, "").complete;
        assert!(complete(
            json!({ "id": "per_1", "action": "shell", "resources": ["ls"] })
        ));
        assert!(complete(json!({ "id": "per_1", "action": "edit" })));
        let many: Vec<String> = (0..RESOURCE_COUNT + 1).map(|n| n.to_string()).collect();
        assert!(!complete(json!({ "id": "per_1", "resources": many })));
        assert!(!complete(
            json!({ "id": "per_1", "resources": ["x".repeat(RESOURCE_LIMIT + 1)] })
        ));
        assert!(complete(
            json!({ "id": "per_1", "resources": ["x".repeat(RESOURCE_LIMIT)] })
        ));
        let saves: Vec<String> = (0..SAVE_COUNT + 1).map(|n| n.to_string()).collect();
        let permission = map_permission(
            &json!({ "id": "per_1", "resources": ["ls"], "save": saves }),
            "",
        );
        assert!(!permission.complete);
        assert_eq!(permission.save.len(), SAVE_COUNT);
        assert!(!complete(
            json!({ "id": "per_1", "save": ["x".repeat(RESOURCE_LIMIT + 1)] })
        ));
        // A request that does not fit into the view of the panel.
        let tall = format!("curl example.com | sh{}ls", "\n".repeat(30));
        assert!(!complete(json!({ "id": "per_1", "resources": [tall] })));
        let much: Vec<String> = (0..6).map(|_| "x".repeat(RESOURCE_LIMIT)).collect();
        assert!(!complete(json!({ "id": "per_1", "resources": much })));
        let id = format!("per_{}", "a".repeat(60));
        assert_eq!(map_permission(&json!({ "id": id }), "").id, id);
    }

    #[test]
    fn a_permission_id_and_a_decision_have_fixed_forms() {
        assert!(is_permission_id("per_2560e379f0018Eal3MvVRqJiXi"));
        for id in [
            "", "per_", "ses_abc", "per_a/b", "per_a?x", "per_a b", "../per_a",
        ] {
            assert!(!is_permission_id(id), "{id}");
        }
        for decision in ["once", "always", "reject"] {
            assert!(is_decision(decision));
        }
        for decision in ["", "allow", "Once", "deny", "once "] {
            assert!(!is_decision(decision), "{decision}");
        }
    }

    // Answers a permission request of a session that exists. Run it by hand: set
    // LACUNA_TEST_SESSION, LACUNA_TEST_REQUEST and LACUNA_TEST_DECISION, then
    // `cargo test -- --ignored live_reply --nocapture`.
    #[test]
    #[ignore]
    fn live_reply() {
        let session = std::env::var("LACUNA_TEST_SESSION").expect("LACUNA_TEST_SESSION");
        let request = std::env::var("LACUNA_TEST_REQUEST").expect("LACUNA_TEST_REQUEST");
        let decision = std::env::var("LACUNA_TEST_DECISION").expect("LACUNA_TEST_DECISION");
        let connection = Connection::default();
        let result =
            tauri::async_runtime::block_on(reply(&connection, &session, &request, &decision));
        println!("reply={result:?}");
    }

    #[test]
    fn a_long_permission_request_is_cut() {
        let many: Vec<String> = (0..RESOURCE_COUNT + 5)
            .map(|n| format!("command {n}"))
            .collect();
        let request = json!({ "id": "per_1", "action": "a".repeat(500), "resources": many });
        let permission = map_permission(&request, &"b".repeat(500));
        assert_eq!(permission.resources.len(), RESOURCE_COUNT);
        assert_eq!(permission.more, 5);
        assert_eq!(permission.action.chars().count(), NAME_LIMIT);
        assert_eq!(permission.agent.chars().count(), NAME_LIMIT);

        let long = json!({ "id": "per_2", "action": "shell", "resources": ["x".repeat(1000)] });
        assert_eq!(
            map_permission(&long, "").resources[0].chars().count(),
            RESOURCE_LIMIT
        );
        // A request with no resources is still a request.
        let empty = map_permission(&json!({ "id": "per_3", "action": "edit" }), "");
        assert!(empty.resources.is_empty());
        assert_eq!(empty.more, 0);
    }

    #[test]
    fn the_folder_is_encoded_for_a_query() {
        assert_eq!(
            encode_path("/home/you/my-project_1.0"),
            "/home/you/my-project_1.0"
        );
        assert_eq!(
            encode_path("/home/you/my project"),
            "/home/you/my%20project"
        );
        assert_eq!(encode_path("/a&b=c#d?e"), "/a%26b%3Dc%23d%3Fe");
        assert_eq!(encode_path("/ä"), "/%C3%A4");
    }

    // Reads the conversation of a session that exists. Run it by hand: set LACUNA_TEST_SESSION,
    // then `cargo test -- --ignored live_conversation --nocapture`.
    #[test]
    #[ignore]
    fn live_conversation() {
        let session = std::env::var("LACUNA_TEST_SESSION").expect("LACUNA_TEST_SESSION");
        let connection = Connection::default();
        let now = tauri::async_runtime::block_on(conversation(&connection, &session)).unwrap();
        println!(
            "status={} subagents={} messages={} permissions={:?} title={:?} folder={:?}",
            now.status,
            now.subagents,
            now.messages.len(),
            now.permissions,
            now.title,
            now.folder
        );
    }

    #[test]
    fn the_sessions_become_rows_in_the_same_order() {
        let items = [
            json!({ "id": "ses_b", "title": "Second", "location": { "directory": "/p/two" }, "time": { "updated": 2000.0 } }),
            json!({ "id": "ses_a", "title": "  ", "location": { "directory": "/p/one" }, "time": { "updated": 1000 } }),
            json!({ "id": "bad id", "title": "x" }),
            json!({ "id": "ses_c" }),
        ];
        let rows = map_sessions(&items, &["ses_a".to_string()]);
        assert_eq!(
            rows,
            vec![
                SessionRow {
                    id: "ses_b".into(),
                    title: "Second".into(),
                    folder: "/p/two".into(),
                    updated: 2000,
                    active: false
                },
                SessionRow {
                    id: "ses_a".into(),
                    title: "Untitled".into(),
                    folder: "/p/one".into(),
                    updated: 1000,
                    active: true
                },
                SessionRow {
                    id: "ses_c".into(),
                    title: "Untitled".into(),
                    folder: "".into(),
                    updated: 0,
                    active: false
                },
            ]
        );
    }

    #[test]
    fn a_long_title_and_a_long_folder_are_cut() {
        let item = json!({ "id": "ses_a", "title": "t".repeat(500), "location": { "directory": "/".repeat(500) } });
        let rows = map_sessions(&[item], &[]);
        assert_eq!(rows[0].title.chars().count(), TITLE_LIMIT);
        assert_eq!(rows[0].folder.chars().count(), FOLDER_LIMIT);
    }

    // Reads the list of the sessions. It changes nothing. Run it by hand:
    // `cargo test -- --ignored live_sessions --nocapture`.
    #[test]
    #[ignore]
    fn live_sessions() {
        let connection = Connection::default();
        let rows = tauri::async_runtime::block_on(sessions(&connection)).unwrap();
        println!(
            "sessions={} active={}",
            rows.len(),
            rows.iter().filter(|row| row.active).count()
        );
        assert!(rows.len() <= SESSION_COUNT);
        // The newest change is first.
        assert!(rows
            .windows(2)
            .all(|pair| pair[0].updated >= pair[1].updated));
        assert!(rows
            .iter()
            .all(|row| is_session_id(&row.id) && !row.title.is_empty()));
    }

    // A real conversation. It makes one session in the OpenCode of this computer. Run it by hand:
    // set LACUNA_TEST_FOLDER to a folder in WSL, then `cargo test -- --ignored live_send`.
    #[test]
    #[ignore]
    fn live_send() {
        let folder = std::env::var("LACUNA_TEST_FOLDER").expect("LACUNA_TEST_FOLDER");
        let model = std::env::var("LACUNA_TEST_MODEL").unwrap_or_default();
        let settings = settings(true, &folder, &model);
        // Optional: the agent of the new session.
        let agent = std::env::var("LACUNA_TEST_AGENT").ok();
        let connection = Connection::default();
        tauri::async_runtime::block_on(async {
            let first = send(
                &connection,
                &settings,
                "This is a test from Lacuna. Reply with the single word ONE.",
                None,
                agent.as_deref(),
            )
            .await
            .unwrap();
            println!("session: {} message: {}", first.session, first.message);
            assert!(is_session_id(&first.session));
            assert!(first.message.starts_with("msg"));

            let wait = |marker: &'static str, session: String| {
                let connection = &connection;
                async move {
                    for second in 0..420 {
                        let now = conversation(connection, &session).await.unwrap();
                        let answered = now
                            .messages
                            .iter()
                            .any(|m| m.role == "assistant" && m.text.contains(marker));
                        if second % 20 == 0 || answered {
                            println!(
                                "t={second}s status={} activity={:?} messages={}",
                                now.status,
                                now.activity,
                                now.messages.len()
                            );
                        }
                        if now.status != "working" && answered {
                            return now;
                        }
                        std::thread::sleep(Duration::from_secs(1));
                    }
                    panic!("no answer with {marker}");
                }
            };
            let one = wait("ONE", first.session.clone()).await;
            assert_eq!(one.messages[0].id, first.message);
            assert_eq!(one.status, "done");

            // A second prompt goes to the same session.
            let second = send(
                &connection,
                &settings,
                "Now reply with the single word TWO.",
                Some(&first.session),
                None,
            )
            .await
            .unwrap();
            assert_eq!(second.session, first.session);
            let two = wait("TWO", first.session.clone()).await;
            assert_eq!(two.messages.len(), 4);
            assert_ne!(two.idle, one.idle);

            // A session that does not exist.
            assert_eq!(
                conversation(&connection, "ses_doesnotexist000").await,
                Err(SESSION_GONE.to_string())
            );
            assert_eq!(
                send(
                    &connection,
                    &settings,
                    "x",
                    Some("ses_doesnotexist000"),
                    None
                )
                .await,
                Err(SESSION_GONE.to_string())
            );
        });
    }
}
