//! What a host says of the providers, for tests and the pictures taken off screen.

use gpui_kit::App;
use koyo_agent::protocol::cli::CliStatus;
use koyo_agent::protocol::methods::{ProviderCapabilities, ProviderState, ProviderStatus};

use crate::providers::{self, KnownProvider};

/// What the host says of `provider` when it's installed and ready, with its own CLI if its
/// chats can run in one.
pub fn said(provider: KnownProvider, cli: Option<CliStatus>) -> ProviderStatus {
    ProviderStatus {
        provider: provider.id().to_owned(),
        name: provider.display_name().to_owned(),
        state: ProviderState::Ready,
        executable: Some(format!("/usr/local/bin/{}", provider.id())),
        version: None,
        account: None,
        message: None,
        capabilities: ProviderCapabilities::all(),
        auth_method: None,
        install_command: None,
        sign_in_command: None,
        instructions: None,
        cli,
    }
}

/// How the host says a CLI at `program` runs chats, with nothing of Koyo's added and no setup.
pub fn cli_said(program: &str) -> CliStatus {
    CliStatus {
        program: program.to_owned(),
        adds: Vec::new(),
        arguments: Vec::new(),
        setup: None,
        instructions: None,
        marks_title: false,
    }
}

/// The host says Claude Code and Antigravity are ready, each with a CLI of its own, and says
/// nothing of Gemini CLI.
pub fn two_agents(cx: &mut App) {
    let said = vec![
        said(KnownProvider::Claude, Some(cli_said("/bin/claude"))),
        said(KnownProvider::Antigravity, Some(cli_said("/bin/agy"))),
    ];
    providers::statuses_heard(said, cx);
}
