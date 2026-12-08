//! What a host says of the providers, for tests and the pictures taken off screen.

use gpui_kit::App;
use koyo_agent::protocol::cli::CliStatus;
use koyo_agent::protocol::methods::{
    ChatViewStatus, ProviderCapabilities, ProviderState, ProviderStatus,
};
use koyo_daemon::harnesses::Harness;

use crate::providers::Shown as _;

/// What the host says of `provider` when it's installed and ready, with its own CLI if its
/// chats can run in one.
pub fn said(provider: Harness, cli: Option<CliStatus>) -> ProviderStatus {
    ProviderStatus {
        provider: provider.word().to_owned(),
        name: provider.name().to_owned(),
        state: ProviderState::Ready,
        executable: Some(format!("/usr/local/bin/{}", provider.word())),
        version: None,
        account: None,
        message: None,
        auth_method: None,
        install_command: None,
        sign_in_command: None,
        chat_view: provider.has_chat_view().then(|| ChatViewStatus {
            capabilities: ProviderCapabilities::all(),
            instructions: None,
        }),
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
        takes_choices: true,
    }
}

/// The host says Claude Code and Antigravity are ready, each with a CLI of its own, and says
/// nothing of Gemini CLI.
#[cfg(test)]
pub fn two_agents(cx: &mut App) {
    agents(&[(Harness::Claude, "/bin/claude"), (Harness::Antigravity, "/bin/agy")], cx);
}

/// The host says each of `clis` is ready, its chats able to run in its own CLI at the program
/// named with it, and says nothing of the others.
pub fn agents(clis: &[(Harness, &str)], cx: &mut App) {
    let said = (clis.iter()).map(|(provider, program)| said(*provider, Some(cli_said(program))));
    agents_said(said.collect(), cx);
}

/// The host of the window's chats says `statuses` of the providers, and nothing of the others.
pub fn agents_said(statuses: Vec<ProviderStatus>, cx: &mut App) {
    let Some((_, shell)) = crate::control::main_shell(cx) else {
        return log::error!("no window's chats to hear what the host says of the providers");
    };
    let held = shell.read(cx).chats().read(cx).providers().clone();
    held.update(cx, |held, cx| {
        *held = statuses;
        cx.notify();
    });
}
