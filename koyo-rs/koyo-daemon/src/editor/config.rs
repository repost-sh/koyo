//! The server's settings, which code-server reads from one file, and the command it starts
//! with.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// The cookie code-server knows a signed-in browser by.
pub const COOKIE: &str = "code-server-session";

/// Where the server listens: a port on this machine's loopback, or a Unix socket only its
/// owner may connect to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Listen {
    Port(u16),
    Socket(PathBuf),
}

/// The server's settings: where it listens, the secret its pages carry, where its data goes in
/// `dir` (VS Code's shared data too, which it would keep in the person's home), and what it
/// leaves out that Koyo has no use for.
#[must_use]
pub fn config(listen: &Listen, secret: &str, dir: &Path) -> String {
    let quoted = |text: &str| serde_json::Value::from(text).to_string();
    let path = |name: &str| quoted(&dir.join(name).to_string_lossy());
    let listening = match listen {
        Listen::Port(port) => vec![format!("bind-addr: 127.0.0.1:{port}")],
        Listen::Socket(socket) => vec![
            format!("socket: {}", quoted(&socket.to_string_lossy())),
            "socket-mode: \"600\"".to_owned(),
        ],
    };
    let lines = listening.into_iter().chain([
        "auth: password".to_owned(),
        format!("hashed-password: {}", quoted(secret)),
        "cert: false".to_owned(),
        format!("user-data-dir: {}", path("user")),
        format!("extensions-dir: {}", path("extensions")),
        "disable-telemetry: true".to_owned(),
        "disable-update-check: true".to_owned(),
        "disable-workspace-trust: true".to_owned(),
        "disable-getting-started-override: true".to_owned(),
        "disable-file-downloads: true".to_owned(),
        "disable-proxy: true".to_owned(),
        "ignore-last-opened: true".to_owned(),
        "app-name: Koyo".to_owned(),
        "vscode-option:".to_owned(),
        format!(
            "  - {}",
            quoted(&format!("shared-data-dir={}", dir.join("shared").display()))
        ),
    ]);
    lines.map(|line| line + "\n").collect()
}

/// The settings a workbench starts with, where an extension's defaults don't reach: the ones
/// VS Code keeps to the person's own settings, and the ones it reads before any extension has
/// said its defaults, which the first load would otherwise show without. No menu button, no AI
/// chat and its side bar, no welcome page, no telemetry, and no asking before it closes: in a
/// browser's tab the workbench asks "Leave site?" of whoever closes it with a key held, which a
/// ⌘Q pressed in the Editor would meet. They're the person's settings from then on: a caller
/// writes them only where there are none.
#[must_use]
pub fn settings() -> String {
    let seeded = serde_json::json!({
        "window.menuBarVisibility": "hidden",
        "window.confirmBeforeClose": "never",
        "chat.disableAIFeatures": true,
        "workbench.secondarySideBar.defaultVisibility": "hidden",
        "workbench.statusBar.visible": false,
        "workbench.startupEditor": "none",
        "telemetry.telemetryLevel": "off",
    });
    serde_json::to_string_pretty(&seeded).unwrap_or_default() + "\n"
}

/// The Node the server and its extension hosts run in, which names their processes.
#[must_use]
pub fn node_in(tree: &Path) -> PathBuf {
    tree.join("lib/node")
}

/// The command that starts the server of `tree` with the settings in `config`: its Node first,
/// then the single-process launcher built alongside the companion extension, which skips
/// code-server's parent wrapper process to halve its memory and its start, when the tree has
/// it.
#[must_use]
pub fn argv(tree: &Path, config: &Path) -> Vec<OsString> {
    let launcher = tree.join("lib/vscode/extensions/koyo-editor/launch.js");
    let mut argv = vec![node_in(tree).into_os_string()];
    if launcher.is_file() {
        argv.push(launcher.into_os_string());
    }
    argv.extend([tree.into(), "--config".into(), config.into()]);
    argv
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_server_on_a_port_binds_it_and_names_its_secret_and_its_folders() {
        let dir = Path::new("/data/An \"Editor\"");
        let written = config(&Listen::Port(6299), "5ec2e7", dir);
        assert!(written.starts_with("bind-addr: 127.0.0.1:6299\n"));
        assert!(written.contains("hashed-password: \"5ec2e7\"\n"));
        assert!(written.contains("disable-proxy: true\n"));
        assert!(written.contains("ignore-last-opened: true\n"));
        assert!(written.contains("user-data-dir: \"/data/An \\\"Editor\\\"/user\"\n"));
        assert!(!written.contains("socket"));
    }

    #[test]
    fn a_server_on_a_socket_listens_there_for_its_owner_alone_and_binds_no_port() {
        let socket = PathBuf::from("/data/editor/w1/server.sock");
        let written = config(&Listen::Socket(socket), "5ec2e7", Path::new("/data/editor/w1"));
        assert!(written.starts_with("socket: \"/data/editor/w1/server.sock\"\nsocket-mode: \"600\"\n"));
        assert!(!written.contains("bind-addr"));
    }

    #[test]
    fn the_seeded_settings_are_json_that_hides_what_koyo_has_no_use_for() {
        let seeded: serde_json::Value =
            serde_json::from_str(&settings()).expect("the settings are JSON");
        assert_eq!(seeded["window.confirmBeforeClose"], "never");
        assert_eq!(seeded["chat.disableAIFeatures"], true);
    }
}
