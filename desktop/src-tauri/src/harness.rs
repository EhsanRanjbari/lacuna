// The types that the floating panel gets from a harness: the program of the coding agent.
// The types have the form of OpenCode, which was the first harness.

use serde::{Deserialize, Serialize};

// The harness that the agent mode uses.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum Kind {
    // The OpenCode service that runs in WSL.
    #[default]
    #[serde(rename = "opencode")]
    OpenCode,
    // Claude Code, which Lacuna starts in WSL and talks to with the Agent Client Protocol.
    #[serde(rename = "claude-code")]
    ClaudeCode,
}

// What the harness can do for the panel. The panel hides a control that has no function.
#[derive(Debug, PartialEq, Serialize)]
pub struct Features {
    // A list of the sessions, to continue an old one.
    pub sessions: bool,
    // A list of the agents, to select one for a session.
    pub agents: bool,
    // The id of the agent of a session for which the harness gives no agent.
    pub default_agent: &'static str,
}

impl Kind {
    pub fn features(self) -> Features {
        Features {
            sessions: true,
            agents: true,
            default_agent: match self {
                Kind::OpenCode => "build",
                Kind::ClaudeCode => crate::acp::DEFAULT_AGENT,
            },
        }
    }
}

#[derive(Debug, PartialEq, Serialize)]
pub struct Sent {
    // The session that got the prompt.
    pub session: String,
    // The id of the prompt in that session.
    pub message: String,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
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
    // The model that the session uses, as a short text for the page. Empty if not known.
    pub model: String,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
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
    // What the harness permits later when the answer is "always": the patterns that OpenCode
    // stores, or the name of that answer in a different harness.
    pub save: Vec<String>,
    // False if a part of the request was cut for the page. Such a request cannot be
    // permitted from the panel, because the user does not see all of it.
    pub complete: bool,
    // The request has the answer "always".
    pub always: bool,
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
