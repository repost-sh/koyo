//! The hosts' workspace services (`docs/remote.md` 7.2) as the app reaches them: this machine's,
//! the app's own, which it starts when none runs and restarts when another build's runs, kept
//! with the app's session with it among this machine's own daemons (`crate::hosts::Own`), as
//! every host's session is, the one every project and worktree flow acts through. What the app heard of each
//! host's facts is kept here, and Cloud on each host as the window follows it (`docs/cloud.md`
//! 3.1), for Settings, Add Server and New Worktree to read; and the projects the window holds,
//! as it last said, for what's of the app rather than the window (`known_projects`).
//!
//! This machine's service is found as the app starts (`init`), what the app kept of the host's
//! settings before the service did carried into its store first (`carry`). Tests start no service
//! and read none, as the person's projects aren't theirs: a test that needs one has a stand-in
//! answer (`crate::hosts::Hosts::use_own_workspace`), and one that only feeds lists does without.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;

use futures::channel::mpsc::{UnboundedReceiver, unbounded};
use gpui_kit::{App, Global, Task};
use koyo_host::daemons::Daemon;
use koyo_workspace_control::{
    Client, ClientError, Cloud, Facts, Notice, OwnWorkspace, Session, WorkspaceDir,
};

use crate::blocking::{self, Blocking};
use crate::hosts::{Host, Hosts};
use crate::place::before::Naming;
use crate::place::{HostId, Key};

mod carry;
#[cfg(test)]
pub(crate) mod stand_in;
#[cfg(test)]
mod tests;
pub(crate) mod wire;

/// What the app heard of each host, and what the window holds.
#[derive(Default)]
struct Services {
    /// The projects the window holds, by key, each with its name, in its order: as it last said
    /// (`hold`).
    projects: Vec<(Key, String)>,
    /// What each host said of itself, last.
    facts: HashMap<HostId, Facts>,
    /// Cloud on each host, as the window follows it (`cloud.follow`): as it is while the host's
    /// connection lasts, and as it last was after, until it's followed again.
    clouds: HashMap<HostId, HeardCloud>,
    /// The hosts asked to prepare for Cloud again (`try_again`) that haven't answered yet.
    trying: HashSet<HostId>,
    /// The projects this launch carried into this machine's service's store (`carry`).
    carried: Vec<PathBuf>,
}

impl Global for Services {}

/// Cloud on a host as the host last said it.
struct HeardCloud {
    cloud: Cloud,
    /// Whether the connection it was said on lasts: once that ends, Cloud there is only as it
    /// last was, not as it is.
    lasting: bool,
}

/// Finds this machine's service as the app starts, where the program that runs it is looked for
/// on the file system: in the app's data folder, run as `koyo workspace` (`koyo_host::daemons`).
/// What the settings file at `settings` kept of the host's settings is carried into its store
/// first, when that file is the data folder's own, as the app's is: settings kept elsewhere, as a
/// visual check's are, are no host's. The service, with the app's session with it, for the hosts
/// registry: each of its connections is to this build's service alone (`OwnWorkspace::client`).
pub(crate) fn init(
    settings: Option<&Path>,
    cx: &mut App,
    may: Blocking<'_>,
) -> Option<(OwnWorkspace, Arc<Session>)> {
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
            let connecting = own.clone();
            let session = Session::new(move || connecting.client(env!("CARGO_PKG_VERSION")));
            Some((own, Arc::new(session)))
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

/// The projects the window holds, by key, each with its name, in its order, as it last said:
/// those a host holds, or that the window kept on a host not heard from yet (`docs/hosts.md` 6.1).
pub(crate) fn known_projects(cx: &App) -> Vec<(Key, String)> {
    cx.try_global::<Services>()
        .map(|services| services.projects.clone())
        .unwrap_or_default()
}

/// Notes that the window holds `projects`, by key, each with its name, in its order.
pub(crate) fn hold(projects: Vec<(Key, String)>, cx: &mut App) {
    cx.default_global::<Services>().projects = projects;
}

/// Has the own service `own` answer as this build's: met running as another build's, as its
/// version file says, it's stopped, and the next connection starts this one's
/// (`OwnWorkspace::make_current`).
pub(crate) fn make_current(own: &OwnWorkspace, _: Blocking<'_>) -> Result<(), ClientError> {
    own.make_current().map_err(ClientError::Io)
}

/// What this machine's service, `workspace` with the session with it, names its projects and
/// their worktrees, as the kept files are carried over as they're read at launch
/// (`place::before`): each asked the first time a file needs it, the service made this build's
/// first; none where it can't be reached, or there's none, as in a test.
pub(crate) fn naming<'a>(
    workspace: Option<&(OwnWorkspace, Arc<Session>)>,
    may: Blocking<'a>,
) -> Naming<'a> {
    let Some((own, session)) = workspace.cloned() else {
        return Naming::default();
    };
    let lists = Arc::clone(&session);
    let projects = move || {
        let projects = make_current(&own, may)
            .and_then(|()| lists.client())
            .and_then(|client| client.projects());
        projects
            .inspect_err(|error| log::warn!("the workspace service didn't name its projects: {error}"))
            .unwrap_or_default()
    };
    let worktrees = move |project: &Path| {
        let worktrees = (session.client())
            .and_then(|client| client.worktrees(project))
            .map(|listing| listing.worktrees);
        worktrees
            .inspect_err(|error| {
                log::warn!(
                    "the workspace service didn't name the worktrees of {}: {error}",
                    project.display()
                );
            })
            .unwrap_or_default()
    };
    Naming::new(projects, worktrees)
}

/// What `session` tells besides answers, as it comes, for the main thread to take in: the host's
/// projects as one is added or removed, each followed project's worktrees as they change, Cloud
/// on the host as it changes, and word when the connection ends.
pub(crate) fn notices(session: &Session) -> Option<UnboundedReceiver<Notice>> {
    let inbox = session.subscribe();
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

/// What `host` said of itself last, if it did.
pub(crate) fn facts<'a>(host: &HostId, cx: &'a App) -> Option<&'a Facts> {
    cx.try_global::<Services>()?.facts.get(host)
}

/// Notes what `host` said of itself.
pub(crate) fn told_facts(host: HostId, facts: Facts, cx: &mut App) {
    cx.default_global::<Services>().facts.insert(host, facts);
}

/// Cloud on `host` as the window follows it, once the host said: as it is while the host's
/// connection lasts, as it last was after.
pub(crate) fn cloud<'a>(host: &HostId, cx: &'a App) -> Option<&'a Cloud> {
    cx.try_global::<Services>()?.clouds.get(host).map(|heard| &heard.cloud)
}

/// Cloud on `host` as it is: as the host said it on the connection that lasts, and none once
/// that connection ended, until the host says it again.
pub(crate) fn cloud_now<'a>(host: &HostId, cx: &'a App) -> Option<&'a Cloud> {
    let heard = cx.try_global::<Services>()?.clouds.get(host)?;
    heard.lasting.then_some(&heard.cloud)
}

/// Notes Cloud on `host` as the host said it, following it.
pub(crate) fn told_cloud(host: HostId, cloud: Cloud, cx: &mut App) {
    let heard = HeardCloud { cloud, lasting: true };
    cx.default_global::<Services>().clouds.insert(host, heard);
}

/// Notes that the connection `host` said Cloud on ended: Cloud there stays as it last was, no
/// longer as it is.
pub(crate) fn cloud_ended(host: &HostId, cx: &mut App) {
    if let Some(heard) = cx.default_global::<Services>().clouds.get_mut(host) {
        heard.lasting = false;
    }
}

/// Has `host` prepare for Cloud again from its start: Try Again, on Add Server's sheet or a
/// server's row (`docs/cloud.md` 6.5, 6.6). It's [`trying`] until the host answers; done with why
/// it couldn't be asked, if it couldn't. How the preparation goes, Cloud there says as it
/// changes.
pub(crate) fn try_again(host: HostId, cx: &mut App) -> Task<Result<(), String>> {
    let asking = on_host(&host, cx, Client::prepare_cloud);
    cx.default_global::<Services>().trying.insert(host);
    cx.spawn(async move |cx| {
        let tried = asking.await;
        cx.update(|cx| {
            cx.default_global::<Services>().trying.remove(&host);
        });
        tried
    })
}

/// Whether `host` was asked to prepare for Cloud again (`try_again`) and hasn't answered yet.
pub(crate) fn trying(host: &HostId, cx: &App) -> bool {
    cx.try_global::<Services>()
        .is_some_and(|services| services.trying.contains(host))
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

/// Has `host`'s workspace service do `call` on the connection now, off the main thread: done with
/// what it answered, or with why it couldn't be reached.
pub(crate) fn on_host<T: Send + 'static>(
    host: &HostId,
    cx: &App,
    call: impl FnOnce(&Client) -> Result<T, ClientError> + Send + 'static,
) -> Task<Result<T, String>> {
    in_session(host, cx, move |session| {
        session.client().and_then(|client| call(&client))
    })
}

/// Has the app's session with `host`'s workspace service do `call`, off the main thread: done
/// with what it answered, or with why it couldn't be reached.
pub(crate) fn in_session<T: Send + 'static>(
    host: &HostId,
    cx: &App,
    call: impl FnOnce(&Session) -> Result<T, ClientError> + Send + 'static,
) -> Task<Result<T, String>> {
    let workspace = Hosts::global(cx).get(host).and_then(Host::workspace);
    let Some(session) = workspace.map(Arc::clone) else {
        return Task::ready(Err(unreached()));
    };
    blocking::spawn(cx.background_executor(), move |_| {
        call(&session).map_err(|error| error.to_string())
    })
}

/// Has the view `cx` is of drawn again whenever what the app heard of a host changes.
pub(crate) fn observe<V: 'static>(cx: &mut gpui_kit::Context<V>) -> gpui_kit::Subscription {
    observe_with(cx, |_, _| {})
}

/// Has the view `cx` is of take each change of what the app heard of a host through `heard`,
/// then drawn again.
pub(crate) fn observe_with<V: 'static>(
    cx: &mut gpui_kit::Context<V>,
    mut heard: impl FnMut(&mut V, &mut gpui_kit::Context<V>) + 'static,
) -> gpui_kit::Subscription {
    cx.observe_global::<Services>(move |view, cx| {
        heard(view, cx);
        cx.notify();
    })
}
