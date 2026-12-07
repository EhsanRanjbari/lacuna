//! Sends a prompt to a new session of OpenCode, which runs in WSL on the same computer.
//!
//! The service of OpenCode writes its address and its password into a file in WSL at each start.
//! This module reads that file at each send. The password is used for the requests of that send
//! only. It is not stored, not logged, and not given to the page.

use std::{
    io::Read,
    os::windows::process::CommandExt,
    process::{Command, Stdio},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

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
}

impl Settings {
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
        parse_model(&self.model).map(|_| ())
    }
}

// The command is for the floating panel only, and only when the user switched the feature on.
pub fn check_caller(window: &str, settings: &Settings) -> Result<(), String> {
    if window != "panel" {
        return Err("This window cannot send to OpenCode.".into());
    }
    if !settings.enabled {
        return Err("OpenCode is off in the settings.".into());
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

#[derive(Deserialize)]
struct Service {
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

fn session_body(settings: &Settings) -> Result<Value, String> {
    let mut body = json!({ "location": { "directory": settings.folder } });
    if let Some((provider, model)) = parse_model(&settings.model)? {
        body["model"] = json!({ "providerID": provider, "id": model });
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

// The error itself is not used in the text: it can contain the address.
fn request_error(error: reqwest::Error) -> String {
    if error.is_timeout() {
        NO_ANSWER.into()
    } else {
        "OpenCode is not running.".into()
    }
}

async fn post(
    client: &reqwest::Client,
    service: &Service,
    path: &str,
    body: &Value,
) -> Result<Value, String> {
    let url = format!("{}{path}", service.url.trim_end_matches('/'));
    let response = client
        .post(url)
        .basic_auth(USER_NAME, Some(&service.password))
        .json(body)
        .send()
        .await
        .map_err(request_error)?;
    let status = response.status();
    let text = response.text().await.map_err(request_error)?;
    if !status.is_success() {
        return Err(error_text(status.as_u16(), &text));
    }
    serde_json::from_str(&text).map_err(|_| "The answer of OpenCode cannot be read.".to_string())
}

// Makes a new session and sends the text to it. Returns the id of the session.
pub async fn send(settings: &Settings, text: &str) -> Result<String, String> {
    let body = session_body(settings)?;
    let raw = tauri::async_runtime::spawn_blocking(read_service_file)
        .await
        .map_err(|_| "WSL did not answer.".to_string())??;
    let service = parse_service(&raw)?;

    // No proxy and no redirect: the password must not go to a different address.
    let client = reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(CONNECT_LIMIT)
        .timeout(REQUEST_LIMIT)
        .build()
        .map_err(|_| "The connection cannot be made.".to_string())?;

    let session = post(&client, &service, "/api/session", &body).await?;
    let id = session["data"]["id"]
        .as_str()
        .ok_or("The answer of OpenCode cannot be read.")?
        .to_string();

    let prompt = json!({ "text": text });
    if let Err(error) = post(
        &client,
        &service,
        &format!("/api/session/{id}/prompt"),
        &prompt,
    )
    .await
    {
        // After a time limit, it is not known if OpenCode got the prompt. The session stays,
        // and the user must look before a second send starts a second agent.
        if error == NO_ANSWER {
            return Err(format!(
                "{NO_ANSWER} Look in OpenCode before you send again."
            ));
        }
        // Do not leave an empty session for each try that fails.
        let url = format!("{}/api/session/{id}", service.url.trim_end_matches('/'));
        let _ = client
            .delete(url)
            .basic_auth(USER_NAME, Some(&service.password))
            .send()
            .await;
        return Err(error);
    }
    Ok(id)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings(enabled: bool, folder: &str, model: &str) -> Settings {
        Settings {
            enabled,
            folder: folder.into(),
            model: model.into(),
        }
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
            session_body(&settings(true, "/home/you/project", "")).unwrap(),
            json!({ "location": { "directory": "/home/you/project" } })
        );
        assert_eq!(
            session_body(&settings(true, "/p", "amazon-bedrock/model-1")).unwrap(),
            json!({
                "location": { "directory": "/p" },
                "model": { "providerID": "amazon-bedrock", "id": "model-1" }
            })
        );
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

    // A real send. It makes one session in the OpenCode of this computer. Run it by hand:
    // set LACUNA_TEST_FOLDER to a folder in WSL, then `cargo test -- --ignored live_send`.
    #[test]
    #[ignore]
    fn live_send() {
        let folder = std::env::var("LACUNA_TEST_FOLDER").expect("LACUNA_TEST_FOLDER");
        let model = std::env::var("LACUNA_TEST_MODEL").unwrap_or_default();
        let settings = settings(true, &folder, &model);
        let id = tauri::async_runtime::block_on(send(
            &settings,
            "This is a connection test from Lacuna. Reply with the single word OK.",
        ))
        .unwrap();
        println!("session: {id}");
        assert!(id.starts_with("ses"));
    }
}
