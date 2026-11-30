//! The agent host as quitting and a restart into an update reach it, and the chats at work on
//! it, which stopping it ends.

use std::sync::Arc;

use gpui_kit::App;
use koyo_agent::agent_client::AgentClient;
use koyo_agent::client::{ClientError, host_dir, request_if_running, stop_host};
use koyo_agent::protocol::methods::{Empty, ThreadsWatch};
use koyo_agent::protocol::model::ThreadSummary;
use koyo_daemon::DaemonDir;

use crate::model::PaneKind;
use crate::settings;

/// The agent host the app's chats run in: reached through the app's own client, which starts
/// it no more once it's stopped, or, with none, in the app's data folder.
pub(crate) enum AgentHost {
    Client(Arc<AgentClient>),
    Folder(DaemonDir),
}

impl AgentHost {
    /// The app's: through the window's chats' client, else in the data folder. None in a test
    /// whose chats have no stand-in host, as the person's chats aren't a test's.
    pub(super) fn find(cx: &App) -> Option<AgentHost> {
        let client = crate::control::main_shell(cx)
            .and_then(|(_, shell)| shell.read(cx).chats().read(cx).client());
        if let Some(client) = client {
            return Some(AgentHost::Client(client));
        }
        let data = settings::data_dir().filter(|_| !cfg!(test))?;
        Some(AgentHost::Folder(host_dir(&data)))
    }

    /// Where it listens.
    pub(super) fn dir(&self) -> &DaemonDir {
        match self {
            AgentHost::Client(client) => client.dir(),
            AgentHost::Folder(dir) => dir,
        }
    }

    /// Stops it, which stops each chat's turn and ends what it runs in the background; the
    /// app's own client starts it no more. Blocks.
    pub(super) fn stop_for_good(&self) -> Result<(), ClientError> {
        match self {
            AgentHost::Client(client) => client.stop_for_good(),
            AgentHost::Folder(dir) => stop_host(dir),
        }
    }
}

/// The titles of the chats at work on the host in `dir`, asked of one that runs there,
/// starting none.
pub(super) fn at_work(dir: &DaemonDir) -> Vec<String> {
    match request_if_running::<ThreadsWatch>(dir, &Empty {}) {
        Ok(summaries) => titles(&summaries.unwrap_or_default()),
        Err(error) => {
            log::warn!("couldn't list the chats at work before quitting: {error}");
            Vec::new()
        }
    }
}

/// The titles of the chats among `summaries` that are at work, sorted.
pub(super) fn titles(summaries: &[ThreadSummary]) -> Vec<String> {
    let mut titles: Vec<String> = (summaries.iter())
        .filter(|summary| works(summary))
        .map(|summary| match summary.title.trim() {
            "" => PaneKind::Chat.new_tab_title().to_owned(),
            title => title.to_owned(),
        })
        .collect();
    titles.sort();
    titles
}

/// Whether a chat is at work, or waits for the person, all of which stopping the host would end.
pub(super) fn works(summary: &ThreadSummary) -> bool {
    summary.work().any() || summary.needs.is_some()
}
