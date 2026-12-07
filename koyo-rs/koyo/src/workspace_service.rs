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

use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;

use futures::channel::mpsc::{UnboundedReceiver, unbounded};
use gpui_kit::{App, Global};
use koyo_host::daemons::Daemon;
use koyo_workspace_control::{
    Client, ClientError, DAEMON_VERSION, Facts, Notice, OwnWorkspace, Project, WorkspaceDir,
};

use crate::blocking::{self, Blocking};
use crate::place::before::Names;
use crate::place::{HostId, Key};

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

/// The projects the app knows, by key, each with its name and the hosts that hold it as far as
/// it knows: those that listed it when last heard, and those the window kept it on
/// (`shell::KeptWindow`) that weren't heard yet. A project stays, in its space and with its tabs,
/// while a host holds it: it goes once every host that held it was heard without it
/// (`docs/hosts.md` 6.1).
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Heard {
    /// The hosts whose lists of projects the app heard.
    hosts: BTreeSet<HostId>,
    /// Each project known, in the order it was first known; held by none once it's gone.
    projects: Vec<Known>,
}

/// A project the app knows.
#[derive(Clone, Debug, PartialEq)]
struct Known {
    key: Key,
    name: String,
    holders: BTreeSet<HostId>,
}

impl Heard {
    /// Notes that `host` lists `projects`, in its order: it holds them, and no other.
    pub(crate) fn hear(&mut self, host: HostId, projects: &[Project]) {
        self.hosts.insert(host);
        for known in &mut self.projects {
            match projects.iter().find(|listed| listed.key == known.key) {
                Some(listed) => {
                    known.holders.insert(host);
                    known.name.clone_from(&listed.name);
                }
                None => {
                    known.holders.remove(&host);
                }
            }
        }
        for listed in projects {
            if !self.projects.iter().any(|known| known.key == listed.key) {
                self.projects.push(Known {
                    key: listed.key.clone(),
                    name: listed.name.clone(),
                    holders: BTreeSet::from([host]),
                });
            }
        }
    }

    /// Notes that the window kept the project `key`, called `name`, with worktrees on `hosts`:
    /// those not heard from yet hold it until they are.
    pub(crate) fn kept(
        &mut self,
        (key, name): (&Key, &str),
        hosts: impl IntoIterator<Item = HostId>,
    ) {
        let unheard: BTreeSet<HostId> = (hosts.into_iter())
            .filter(|host| !self.hosts.contains(host))
            .collect();
        if unheard.is_empty() {
            return;
        }
        match self.projects.iter_mut().find(|known| known.key == *key) {
            Some(known) => known.holders.extend(unheard),
            None => self.projects.push(Known {
                key: key.clone(),
                name: name.to_owned(),
                holders: unheard,
            }),
        }
    }

    fn held(&self) -> impl Iterator<Item = &Known> {
        self.projects.iter().filter(|known| !known.holders.is_empty())
    }

    /// The projects some host holds, in the order they were first known.
    pub(crate) fn projects(&self) -> Vec<Key> {
        self.held().map(|known| known.key.clone()).collect()
    }

    /// Whether `project` stays where the window keeps it: a host holds it.
    pub(crate) fn keeps(&self, project: &Key) -> bool {
        self.held().any(|known| known.key == *project)
    }

    #[cfg(test)]
    pub(crate) fn listing(host: HostId, projects: &[Project]) -> Heard {
        let mut heard = Heard::default();
        heard.hear(host, projects);
        heard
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

/// The projects some host holds, by key, each with its name, in the order they were first
/// known.
pub(crate) fn known_projects(cx: &App) -> Vec<(Key, String)> {
    let Some(services) = cx.try_global::<Services>() else {
        return Vec::new();
    };
    (services.heard.held())
        .map(|known| (known.key.clone(), known.name.clone()))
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

/// What this machine's service, `own`, which `client` reaches, calls its projects and their
/// worktrees, as the kept files are carried over (`crate::shell::carry_over`): as much as it says, none
/// where it can't be reached.
pub(crate) fn names(own: &OwnWorkspace, client: &Client, may: Blocking<'_>) -> Names {
    let projects = make_current(client, own, may).and_then(|()| client.projects());
    let projects = projects
        .inspect_err(|error| log::warn!("the workspace service didn't name its projects: {error}"))
        .unwrap_or_default();
    let listed = (projects.into_iter()).map(|project| {
        let worktrees = (client.worktrees(&project.path)).map(|listing| listing.worktrees);
        let worktrees = worktrees
            .inspect_err(|error| {
                log::warn!("the workspace service didn't name the worktrees of {}: {error}", project.path.display());
            })
            .unwrap_or_default();
        (project, worktrees)
    });
    Names::new(listed.collect())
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
pub(crate) fn hear(host: HostId, projects: &[Project], cx: &mut App) {
    cx.default_global::<Services>().heard.hear(host, projects);
}

/// Notes that the window kept the project `key`, called `name`, with worktrees on `hosts`: it's
/// kept while one of those hasn't been heard from.
pub(crate) fn kept(
    project: (&Key, &str),
    hosts: impl IntoIterator<Item = HostId>,
    cx: &mut App,
) {
    cx.default_global::<Services>().heard.kept(project, hosts);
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
