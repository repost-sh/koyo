//! A saved environment tried as a worktree's container runs it (`docs/cloud.md` 4.2 step 5): a
//! container of its own in the project `koyo-environments`, copied from the environment just made
//! and named after it with `-trial`, which no worktree's container is; started; the commit the
//! environment was made from checked out in its own repository; the project's environment made
//! from that checkout's `.koyo/` (`start::develop`); then `install`, the services and `start`,
//! each that `.koyo/koyo.yml` names, taken in a login shell, and said as it's taken. The
//! container goes however that went, and one a trial cut short left goes first.

use std::path::Path;

use koyo_git::Repo;
use koyo_incus::{IncusError, NewInstance, Source};
use koyo_place::Place;
use koyo_workspace_control::{Count, SaveStep};

use super::Server;
use crate::cloud::base::SNAPSHOT;
use crate::cloud::exec::boot;
use crate::cloud::objects::PROFILE;
use crate::cloud::prepare::ENVIRONMENTS;
use crate::cloud::run;
use crate::cloud::worktrees::devices;
use crate::cloud::worktrees::start::{self, Script, ScriptFailed};

/// What a trial's container's name adds to its environment's.
const TRIAL: &str = "-trial";

/// Tries the environment `environment` of the project whose repository on the server is
/// `repository`, saying each step after the container's with `step` as it's taken, the one before
/// it done, and with `heard` what Nix counts as it makes the project's environment there and
/// Compose as it pulls the services' images: the step that failed, and how.
pub fn trial(
    server: &Server<'_>,
    repository: &Path,
    environment: &str,
    step: &dyn Fn(SaveStep),
    heard: &dyn Fn(Option<Count>),
) -> Result<(), (SaveStep, ScriptFailed)> {
    let name = format!("{environment}{TRIAL}");
    let tried = steps(server, repository, environment, &name, step, heard);
    if let Err(error) = run::remove(&server.client, &name) {
        log::warn!("couldn't remove the trial {name}: {error}");
    }
    tried
}

fn steps(
    server: &Server<'_>,
    repository: &Path,
    environment: &str,
    name: &str,
    step: &dyn Fn(SaveStep),
    heard: &dyn Fn(Option<Count>),
) -> Result<(), (SaveStep, ScriptFailed)> {
    let at = |failed: String| (SaveStep::Container, ScriptFailed::from(failed));
    let incus = |error: IncusError| at(error.to_string());
    let client = &server.client;
    run::remove(client, name).map_err(incus)?;
    let new = NewInstance {
        name,
        source: Source::Snapshot {
            project: ENVIRONMENTS,
            instance: environment,
            snapshot: SNAPSHOT,
        },
        profiles: &[PROFILE],
        config: &run::environment_config(),
        devices: &devices::environment(repository),
    };
    client.create_instance(&new).map_err(incus)?;
    let container = boot(client, server.layout, name).map_err(at)?;
    let place = Place::Container(container.clone());
    let own = Repo::open(&place, Path::new(&server.layout.repository()))
        .map_err(|error| at(error.message))?;
    let checkout = format!("{}/{name}", server.layout.work);
    (own.check_out_environment(Path::new(&checkout))).map_err(|error| at(error.message))?;
    start::develop(&container, &checkout, heard).map_err(|failed| (SaveStep::Container, failed))?;
    let yml = start::written(&container, &checkout).map_err(at)?;
    let scripts = [
        (Script::Install, SaveStep::Install),
        (Script::Services, SaveStep::Services),
        (Script::Start, SaveStep::Start),
    ];
    for (script, said) in scripts.into_iter().filter(|(script, _)| script.named(&yml)) {
        step(said);
        (start::take(&container, &checkout, script, &yml, heard))
            .map_err(|failed| (said, failed))?;
    }
    Ok(())
}
