//! The app's side of the server (`docs/app-control.md` 2): app tool calls through the session's
//! [`Relay`], and `app_launch`.

use koyo_app_api::{CallError, ClientInfo, Command, take_request_id};
use rmcp::model::CallToolResult;
use serde_json::Value;

use crate::launch::{self, Launcher};
use crate::server::Lists;
use crate::socket::{Connect, Relay};
use crate::tools;

pub struct App {
    relay: Relay,
    launcher: Option<Launcher>,
    lists: Lists,
}

impl App {
    /// The app as `connect` reaches it, and `launcher` for `app_launch`, of which the
    /// operations `lists` says are served.
    pub fn new(connect: Connect, launcher: Option<Launcher>, lists: Lists) -> App {
        App {
            relay: Relay::new(connect),
            launcher,
            lists,
        }
    }

    /// Whether `app_launch` is this server's to answer.
    pub fn launches(&self) -> bool {
        self.launcher.is_some()
    }

    /// Which of the app's operations are served.
    pub fn lists(&self) -> Lists {
        self.lists
    }

    /// Answers `app_launch`, or `None` when the server has no launcher.
    pub async fn launch(&self) -> Option<CallToolResult> {
        let launched = self.launcher.as_ref()?.launch().await;
        Some(match launched {
            Ok(output) => tools::success(launch::summary(&output), output),
            Err(error) => tools::app_failure(&error),
        })
    }

    /// Carries out the app tool `name` for `client`, its `requestId` taken from the
    /// arguments and passed as the call's; blocks until the app answers.
    pub fn call(&self, client: &ClientInfo, name: &str, mut args: Value) -> CallToolResult {
        let answered = take_request_id(&mut args)
            .map_err(CallError::from)
            .and_then(|request_id| {
                let command = Command::parse(name, args)?;
                self.relay.call(client, request_id.as_ref(), command)
            });
        match answered {
            Ok(answered) => tools::app_success(answered),
            Err(error) => tools::app_failure(&error),
        }
    }
}
