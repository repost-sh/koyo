//! The hosts' workspace services (`docs/remote.md` 7.2) as the app reaches them: this machine's,
//! the app's own, which it starts when none runs and restarts when another build's runs, kept
//! with its client among this machine's own daemons (`crate::hosts::Own`), as every host's
//! client is, the one every project and worktree flow acts through. What the app heard of each
//! host is kept here: its projects, so a host not heard from yet keeps its projects and their
//! tabs where the window keeps them (`Heard`), and its facts once it said them.
//!
//! This machine's service is found as the app starts (`init`), what the app kept of the host's
//! settings before the service did carried into its store first (`carry`). Tests start no service
//! and read none, as the person's projects aren't theirs: a test that needs one has a stand-in
//! answer (`crate::hosts::Hosts::use_own_workspace`), and one that only feeds lists does without.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;

use futures::channel::mpsc::{UnboundedReceiver, unbounded};
use gpui_kit::{App, Global};
use koyo_host::daemons::Daemon;
use koyo_workspace_control::{
    Client, ClientError, DAEMON_VERSION, Facts, Notice, OwnWorkspace, WorkspaceDir,
};

use crate::blocking::{self, Blocking};
use crate::place::{HostId, WorktreeId};

mod carry;
#[cfg(test)]
pub(crate) mod stand_in;
#[cfg(test)]
mod tests;
pub(crate) mod wire;

/// What the app heard of each host.
#[derive(Default)]
struct Services {
    heard: Heard,
    /// What each host said of itself, last.
    facts: HashMap<HostId, Facts>,
    /// The projects this launch carried into this machine's service's store (`carry`).
    carried: Vec<PathBuf>,
}

impl Global for Services {}

/// The hosts whose lists of projects the app heard, each with its list, in the host's order. A
/// host not heard from yet, as each is until its service first answers, has its projects kept
/// wherever the window keeps them: in their spaces, with their tabs.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Heard {
    lists: HashMap<HostId, Vec<WorktreeId>>,
}

impl Heard {
    /// The projects `host` listed when last heard, if it was.
    pub(crate) fn of(&self, host: &HostId) -> Option<&[WorktreeId]> {
        self.lists.get(host).map(Vec::as_slice)
    }

    /// The projects of every host heard from, each host's in its order.
    pub(crate) fn projects(&self) -> Vec<WorktreeId> {
        let mut lists: Vec<(&HostId, &Vec<WorktreeId>)> = self.lists.iter().collect();
        lists.sort_by_key(|(host, _)| **host);
        (lists.into_iter())
            .flat_map(|(_, projects)| projects.iter().cloned())
            .collect()
    }

    /// Whether `project` stays where the window keeps it: its host lists it, or wasn't heard
    /// from yet.
    pub(crate) fn keeps(&self, project: &WorktreeId) -> bool {
        self.of(&project.host)
            .is_none_or(|listed| listed.contains(project))
    }

    #[cfg(test)]
    pub(crate) fn listing(host: HostId, projects: Vec<WorktreeId>) -> Heard {
        Heard {
            lists: HashMap::from([(host, projects)]),
        }
    }
}

/// Finds this machine's service as the app starts, where the program that runs it is looked for
/// on the file system: in the app's data folder, run as `koyo workspace` (`koyo_host::daemons`).
/// What the settings file at `settings` kept of the host's settings is carried into its store
/// first, when that file is the data folder's own, as the app's is: settings kept elsewhere, as a
/// visual check's are, are no host's. The service, with its client, for the hosts registry.
pub(crate) fn init(
    settings: Option<&Path>,
    cx: &mut App,
    may: Blocking<'_>,
) -> Option<(OwnWorkspace, Arc<Client>)> {
    let mut carried = Vec::new();
    let this = koyo_daemon::data_dir()
        .filter(|_| !cfg!(test))
        .and_then(|data| {
            let daemon = Daemon::workspace(&data)
                .inspect_err(|error| log::warn!("no workspace service for the projects: {error}"))
                .ok()?;
            let command = daemon.command();
            let dir = WorkspaceDir::at(daemon.dir().root());
            let settings = settings.filter(|file| file.parent() == Some(data.as_path()));
            let (own, projects) = own_service(dir, settings, move || command.command(), may);
            carried = projects;
            let client = Arc::new(Client::over(own.connector(), env!("CARGO_PKG_VERSION")));
            Some((own, client))
        });
    cx.set_global(Services {
        carried,
        ..Services::default()
    });
    this
}

/// This machine's own service in `dir`, which `command` starts: what the app kept of the host's
/// settings in the settings file at `settings` is carried into its store first, so the service
/// reads it as it first starts. With the projects carried.
fn own_service(
    dir: WorkspaceDir,
    settings: Option<&Path>,
    command: impl Fn() -> Command + Send + Sync + 'static,
    may: Blocking<'_>,
) -> (OwnWorkspace, Vec<PathBuf>) {
    let carried = (settings.map(|settings| carry::carry(settings, &dir, may))).unwrap_or_default();
    (OwnWorkspace::new(dir, command), carried)
}

/// The projects the app kept before this machine's service did, by their main checkouts, as this
/// launch carried them into its store: none once the service keeps its own. What else the app
/// kept of them before then is brought over with them (the browser's profiles).
pub(crate) fn carried(cx: &App) -> &[PathBuf] {
    cx.try_global::<Services>()
        .map_or(&[], |services| services.carried.as_slice())
}

/// This machine's projects, by their main checkouts, as its service listed them last: none
/// before it answered.
pub(crate) fn projects_here(cx: &App) -> Vec<PathBuf> {
    let heard = cx.try_global::<Services>().and_then(|services| services.heard.of(&HostId::This));
    (heard.unwrap_or_default().iter())
        .map(|project| project.path.clone())
        .collect()
}

/// Has the own service `own`, which `client` reaches, answer as this build's: met running as
/// another build's, it's stopped, and the client's next call starts this one's.
pub(crate) fn make_current(
    client: &Client,
    own: &OwnWorkspace,
    _: Blocking<'_>,
) -> Result<(), ClientError> {
    let welcome = client.welcome()?;
    if welcome.daemon == DAEMON_VERSION {
        return Ok(());
    }
    log::info!(
        "the workspace service runs as build {}, this Koyo's is {DAEMON_VERSION}: restarting it",
        welcome.daemon
    );
    client.disconnect();
    own.stop().map_err(ClientError::Io)
}

/// What `client` tells besides answers, as it comes, for the main thread to take in: the host's
/// projects as one is added or removed, each followed project's worktrees as they change, and
/// word when the connection ends.
pub(crate) fn notices(client: &Client) -> Option<UnboundedReceiver<Notice>> {
    let inbox = client.subscribe();
    let (tell, told) = unbounded();
    let started = blocking::thread("workspace notices", move |_| {
        while let Ok(notice) = inbox.recv() {
            if tell.unbounded_send(notice).is_err() {
                return;
            }
        }
    });
    started
        .inspect_err(|error| log::warn!("couldn't follow the workspace service: {error}"))
        .ok()?;
    Some(told)
}

/// What the app heard of each host's projects.
pub(crate) fn heard(cx: &App) -> Heard {
    cx.try_global::<Services>()
        .map(|services| services.heard.clone())
        .unwrap_or_default()
}

/// Notes that `host` lists `projects`, in its order.
pub(crate) fn hear(host: HostId, projects: Vec<WorktreeId>, cx: &mut App) {
    cx.default_global::<Services>()
        .heard
        .lists
        .insert(host, projects);
}

/// What `host` said of itself last, if it did.
pub(crate) fn facts<'a>(host: &HostId, cx: &'a App) -> Option<&'a Facts> {
    cx.try_global::<Services>()?.facts.get(host)
}

/// Notes what `host` said of itself.
pub(crate) fn told_facts(host: HostId, facts: Facts, cx: &mut App) {
    cx.default_global::<Services>().facts.insert(host, facts);
}

/// `path` as the person reads it on `host`: with `~` for the host's home folder, once the host
/// said which; as it is before.
pub(crate) fn display_on(host: &HostId, path: &Path, cx: &App) -> String {
    let home = facts(host, cx).map(|facts| facts.home.as_path());
    match home.and_then(|home| path.strip_prefix(home).ok()) {
        Some(rest) => format!("~/{}", rest.display()),
        None => path.display().to_string(),
    }
}

/// Why a flow couldn't start: there's no service of the host's to reach.
pub(crate) fn unreached() -> String {
    "Koyo's workspace service can't be reached.".to_owned()
}

/// Has the view `cx` is of drawn again whenever what the app heard of a host changes.
pub(crate) fn observe<V: 'static>(cx: &mut gpui_kit::Context<V>) -> gpui_kit::Subscription {
    cx.observe_global::<Services>(|_, cx| cx.notify())
}
