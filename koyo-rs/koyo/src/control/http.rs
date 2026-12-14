//! The MCP server the app serves over Streamable HTTP while the person has it on (Settings →
//! MCP server): `http://127.0.0.1:<port>/mcp`, on the policy's port. Off, nothing listens.
//! Each MCP session reaches app control in-process, on a connection to its server as the
//! socket's are served, so approval, scopes, confirmations, receipts and the log apply
//! unchanged; its terminal tools reach the daemon as the session's client.

use gpui_kit::App;
use koyo_app_api::ControlError;
use koyo_rpc::Accepted;
use koyo_rpc::channel::Pipe;
use koyo_term_control::catalog::Scope as TerminalScope;
use koyo_term_mcp::http::HttpServer;
use koyo_term_mcp::{Config, Connect, Reach};

use super::rpc::Reached;
use super::{Control, policy};
use crate::{settings, terminals};

/// The running server, and the port it was started on.
pub(crate) struct Serving {
    port: u16,
    server: HttpServer,
}

/// What Settings and `app_status` say about the server.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HttpState {
    /// Its URL, while it serves.
    pub url: Option<String>,
    /// Why it couldn't serve the policy's port, while it's on.
    pub error: Option<String>,
}

/// The server's state now.
pub fn state(cx: &App) -> HttpState {
    let Some(control) = cx.try_global::<Control>() else {
        return HttpState::default();
    };
    HttpState {
        url: control.http.as_ref().map(|serving| serving.server.url()),
        error: control.http_error.clone(),
    }
}

/// Serves MCP over HTTP while the policy has it on, on its port, and stops otherwise. A port
/// that can't be bound is kept as the error Settings shows; the next change tries again.
pub(crate) fn apply(cx: &mut App) {
    let policy = policy(cx);
    let Some(control) = cx.try_global::<Control>() else {
        return;
    };
    let serving = control.http.as_ref().map(|serving| serving.port);
    if !policy.enabled {
        if serving.is_some() || control.http_error.is_some() {
            let control = Control::get_mut(cx);
            control.http = None;
            control.http_error = None;
            log::info!("the MCP server stopped");
        }
        return;
    }
    if serving == Some(policy.port) {
        return;
    }
    let accepted = control.server.accepted().clone();
    Control::get_mut(cx).http = None;
    let started = terminals_config()
        .and_then(|config| HttpServer::start(policy.port, config, connect(accepted)));
    let control = Control::get_mut(cx);
    match started {
        Ok(server) => {
            log::info!("the MCP server serves {}", server.url());
            control.http = Some(Serving {
                port: policy.port,
                server,
            });
            control.http_error = None;
        }
        Err(error) => {
            let message = bind_error(policy.port, &error);
            log::warn!("{message}");
            control.http_error = Some(message);
        }
    }
}

/// Why `port` couldn't be served, as Settings says it.
fn bind_error(port: u16, error: &std::io::Error) -> String {
    match error.kind() {
        std::io::ErrorKind::AddrInUse => {
            format!("Port {port} is in use by another app. Choose another port.")
        }
        std::io::ErrorKind::PermissionDenied => {
            format!("Koyo may not listen on port {port}. Choose another port.")
        }
        _ => format!("Koyo can't listen on port {port}: {error}"),
    }
}

/// How an HTTP session reaches the terminals: the daemon of this data folder, started as this
/// install runs it when none runs, with what an agent may do there by default.
fn terminals_config() -> std::io::Result<Config> {
    let data = settings::data_dir().ok_or_else(|| {
        std::io::Error::new(
            std::io::ErrorKind::NotFound,
            "there's no data folder to find the terminal daemon in",
        )
    })?;
    Ok(Config {
        daemon: Reach::Own(terminals::own_daemon(&data)?),
        release: env!("CARGO_PKG_VERSION"),
        grants: TerminalScope::AGENT.to_vec(),
        cwd: None,
        session: None,
        client: None,
    })
}

/// How each MCP session connects: a client of app control on a connection to its server
/// in-process, served as one its socket took.
fn connect(accepted: Accepted<Reached>) -> Connect {
    koyo_term_mcp::piped(move || {
        let stream = accepted.connect(Reached::Socket).map_err(|error| {
            ControlError::internal(format!("Koyo couldn't reach its own app control: {error}"))
        })?;
        Ok(Pipe::from(stream))
    })
}
