// The types that the floating panel gets from a harness: the program of the coding agent.
// OpenCode is the only harness now, so these types have the form of OpenCode. A second
// harness did not prove them yet.

use serde::{Deserialize, Serialize};

#[derive(Debug, PartialEq, Serialize)]
pub struct Sent {
    // The session that got the prompt.
    pub session: String,
    // The id of the prompt in that session.
    pub message: String,
}

#[derive(Debug, PartialEq, Serialize)]
pub struct Message {
    pub id: String,
    // "user" or "assistant".
    pub role: &'static str,
    pub text: String,
}

#[derive(Debug, PartialEq, Serialize)]
pub struct Conversation {
    // The messages that have text, oldest first.
    pub messages: Vec<Message>,
    // "working", "done" or "failed".
    pub status: &'static str,
    // The tool that runs now, for example "shell". Empty if none runs.
    pub activity: String,
    // The id of the newest item that says that the agent stopped. Empty if there is none.
    pub idle: String,
    // Why the agent stopped, when the status is "failed".
    pub error: String,
    // The permission requests that wait for an answer of the user, in this session and in
    // the sessions of its subagents.
    pub permissions: Vec<Permission>,
    // A subagent of this session works now.
    pub subagents: bool,
    // The title and the folder of the session, so that the user sees where a prompt goes.
    pub title: String,
    pub folder: String,
    // The agent of the session. Empty for the default agent of OpenCode.
    pub agent: String,
}

#[derive(Debug, PartialEq, Serialize)]
pub struct Permission {
    pub id: String,
    // What the agent wants to do, for example "shell".
    pub action: String,
    // The commands or the paths, for example the shell commands.
    pub resources: Vec<String>,
    // The number of resources that are not in the list, because the list was too long.
    pub more: usize,
    // The subagent that asks. Empty if the agent of the session itself asks.
    pub agent: String,
    // The patterns that OpenCode stores as permitted when the answer is "always".
    pub save: Vec<String>,
    // False if a part of the request was cut for the page. Such a request cannot be
    // permitted from the panel, because the user does not see all of it.
    pub complete: bool,
}

// One row of the list of sessions.
#[derive(Debug, PartialEq, Serialize)]
pub struct SessionRow {
    pub id: String,
    pub title: String,
    // The folder in which the session works.
    pub folder: String,
    // The time of the last change, in milliseconds.
    pub updated: u64,
    // The agent of the session, or one of its subagents, works now.
    pub active: bool,
}

// An agent that the user can select for a session.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Agent {
    pub id: String,
    pub name: String,
    pub description: String,
}
