//! An environment's container and its snapshot (`docs/cloud.md` 3.5), named
//! `<project,30>-<tree,12>-<recipe>`: the project's name, the first 12 digits of its `.koyo/`'s
//! tree id, and the base's recipe, so a changed `.koyo/` or a new base makes a new one. It's made
//! in the project `koyo-environments`:
//!
//! 1. a container left by a making that stopped part way removed;
//! 2. a copy of the base's snapshot, with the server's repository of the project shared in;
//! 3. as root, the folder of the agent host's socket made, where the proxy of every copy's CLI
//!    chats' reports listens;
//! 4. as `koyo`, the server's repository trusted by the container's git, as `koyo` there isn't
//!    its owner;
//! 5. the container's own repository, the commit fetched into it, and a checkout of it;
//! 6. Koyo's profile written, then the project's environment made, which fetches the flake's
//!    tools, or the empty one for a commit with no `.koyo/koyo.yml` (`start::develop`);
//! 7. `install` run in a login shell, when there's one;
//! 8. the checkout removed, the repository, `/nix` and the caches kept; for a move's work, the
//!    move's tip kept in its place and nothing of the work left, so no worktree copied from the
//!    environment carries it;
//! 9. the container stopped and its snapshot `ready` taken.
//!
//! When a step fails, the container goes.

use std::path::Path;
use std::time::Duration;

use koyo_git::Repo;
use koyo_incus::{Client, NewInstance, Source, StateChange};
use koyo_place::Place;
use koyo_workspace_control::Count;

use super::{Base, Server};
use crate::cloud::base::{self, SNAPSHOT};
use crate::cloud::exec::{boot, plain};
use crate::cloud::objects::PROFILE;
use crate::cloud::prepare::ENVIRONMENTS;
use crate::cloud::run;
use crate::cloud::worktrees::devices;
use crate::cloud::worktrees::name::stem;
use crate::cloud::worktrees::setup;
use crate::cloud::worktrees::start::{self, Script, ScriptFailed};

/// The most of a project's name an environment's name keeps.
const PROJECT: usize = 30;
/// The digits of a tree id an environment's name keeps.
const TREE: usize = 12;
/// How long an environment's container may take to shut down before its snapshot.
const SHUTDOWN: Duration = Duration::from_secs(120);

/// The name of the environment of the `.koyo/` whose tree id is `tree`, of the project called
/// `project`, made from this base.
pub fn name(project: &str, tree: &str) -> String {
    let stem = stem(project);
    let project = stem[..stem.len().min(PROJECT)].trim_end_matches('-');
    let tree = &tree[..tree.len().min(TREE)];
    format!("{project}-{tree}-{}", base::recipe())
}

/// Whether the environment `name` is made: its container has its snapshot.
pub fn exists(client: &Client, name: &str) -> Result<bool, String> {
    match client.snapshots(name) {
        Ok(snapshots) => Ok(snapshots.iter().any(|snapshot| snapshot.name == SNAPSHOT)),
        Err(error) if error.is_not_found() => Ok(false),
        Err(error) => Err(error.to_string()),
    }
}

/// Makes the environment `name` of `base`, its container removed when a step fails: what
/// `install` printed when it was that. `heard` hears what Nix counts as it makes the project's
/// environment there.
pub fn make(
    server: &Server<'_>,
    base: &Base<'_>,
    name: &str,
    heard: &dyn Fn(Option<Count>),
) -> Result<(), ScriptFailed> {
    let made = make_steps(server, base, name, heard);
    if made.is_err()
        && let Err(error) = run::remove(&server.client, name)
    {
        log::warn!("couldn't remove the environment {name} a making left: {error}");
    }
    made
}

fn make_steps(
    server: &Server<'_>,
    base: &Base<'_>,
    name: &str,
    heard: &dyn Fn(Option<Count>),
) -> Result<(), ScriptFailed> {
    let client = &server.client;
    let incus = |error: koyo_incus::IncusError| error.to_string();
    run::remove(client, name).map_err(incus)?;
    let repository = base.repository.path();
    let new = NewInstance {
        name,
        source: Source::Snapshot {
            project: ENVIRONMENTS,
            instance: &base::name(),
            snapshot: SNAPSHOT,
        },
        profiles: &[PROFILE],
        config: &run::environment_config(),
        devices: &devices::environment(repository),
    };
    client.create_instance(&new).map_err(incus)?;
    let container = boot(client, server.layout, name)?;
    let agents = devices::agents(server.data).to_string_lossy().into_owned();
    let ran = run::as_root(client, name, &["mkdir", "-p", "--", &agents], "/").map_err(incus)?;
    if ran.status != 0 {
        return Err(format!("mkdir exited with {}: {}", ran.status, ran.said).into());
    }
    let trusted = repository.to_string_lossy();
    let safe = ["git", "config", "--global", "--add", "safe.directory", &trusted];
    plain(&container, &safe, container.home())?;
    let place = Place::Container(container.clone());
    let origin = base.repository.remote_url().map_err(|error| error.message)?;
    let own = Repo::init_bare(&place, Path::new(&server.layout.repository()), origin.as_deref())
        .map_err(|error| error.message)?;
    own.take_environment(repository, base.kept)
        .map_err(|error| error.message)?;
    let checkout = format!("{}/{name}", server.layout.work);
    own.check_out_environment(Path::new(&checkout))
        .map_err(|error| error.message)?;
    setup::profile(&container, server.data)?;
    start::develop(&container, &checkout, heard)?;
    start::run(&container, &checkout, Script::Install, heard)?;
    own.remove_environment_checkout(Path::new(&checkout))
        .map_err(|error| error.message)?;
    own.settle_environment(base.kept).map_err(|error| error.message)?;
    let stop = StateChange::Stop { timeout: SHUTDOWN };
    client.change_state(name, stop).map_err(incus)?;
    client.create_snapshot(name, SNAPSHOT).map_err(incus)?;
    Ok(())
}
