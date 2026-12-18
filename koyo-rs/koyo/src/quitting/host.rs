//! The agent host as quitting and a restart into an update reach it, and the chats at work on
//! it, which stopping it ends: this machine's alone, as another machine's is its Koyo's.

use gpui_kit::App;
use koyo_agent::client::{ClientError, connect_if_running, stop_host};
use koyo_daemon::agent_host;
use koyo_agent::methods::ClientKind;
use koyo_agent::own::OwnHost;
use koyo_daemon::DaemonDir;

use crate::model::titles_at_work;
use crate::settings;

/// This machine's agent host: the window's chats' own, which starts it no more once it's
/// stopped, or, with none, the one in the app's data folder.
pub(crate) enum AgentHost {
    Own(OwnHost),
    Folder(DaemonDir),
}

impl AgentHost {
    /// The app's: the window's chats' own, else in the data folder. None in a test whose chats
    /// have no stand-in host, as the person's chats aren't a test's.
    pub(super) fn find(cx: &App) -> Option<AgentHost> {
        let own = crate::control::main_shell(cx).and_then(|(_, shell)| {
            (shell.read(cx).shared.read(cx).chats().read(cx))
                .own_host(cx)
                .cloned()
        });
        if let Some(own) = own {
            return Some(AgentHost::Own(own));
        }
        let data = settings::data_dir().filter(|_| !cfg!(test))?;
        Some(AgentHost::Folder(agent_host::dir(&data)))
    }

    /// Where it listens.
    pub(super) fn dir(&self) -> &DaemonDir {
        match self {
            AgentHost::Own(own) => own.dir(),
            AgentHost::Folder(dir) => dir,
        }
    }

    /// Stops it, which stops each chat's turn and ends what it runs in the background; the
    /// window's chats start it no more. Blocks.
    pub(super) fn stop_for_good(&self) -> Result<(), ClientError> {
        match self {
            AgentHost::Own(own) => own.stop_for_good(),
            AgentHost::Folder(dir) => stop_host(dir, RELEASE),
        }
    }
}

/// The titles of the chats at work on the host in `dir`, asked of one that runs there,
/// starting none.
pub(super) fn at_work(dir: &DaemonDir) -> Vec<String> {
    let listed = connect_if_running(dir, ClientKind::App, RELEASE).and_then(|running| {
        (running.map(|host| host.follow_threads(|_| false)))
            .transpose()
            .map(|followed| followed.map(|(now, _)| now.summaries))
    });
    match listed {
        Ok(summaries) => titles_at_work(&summaries.unwrap_or_default()),
        Err(error) => {
            log::warn!("couldn't list the chats at work before quitting: {error}");
            Vec::new()
        }
    }
}

/// The release the app says it came with as it meets the host.
pub(super) const RELEASE: &str = env!("CARGO_PKG_VERSION");
