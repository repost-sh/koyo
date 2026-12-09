//! What runs each time a worktree's container starts (`docs/cloud.md` 3.5): its making's last
//! steps, and, once it's made, every later start's, the server's boot or **Restart Container**:
//!
//! 1. Koyo's files in its home (`setup`): the terminal's resources and the profile;
//! 2. the project's environment made from the checkout's own `.koyo/` ([`develop`]), so a change
//!    there reaches the container when it starts again, and never in between;
//! 3. the checkout's `start` run in a login shell ([`run`]), then noted on the container as run
//!    for the start it last had ([`started`]).
//!
//! `install` runs the same way, once, as the container is made, or, for a container a move made,
//! at its keeper's first start, while it's due there ([`INSTALL`]). Each later start runs them
//! all again ([`Service::start_sequence`]), with the server copy's synced files among Koyo's
//! (`synced`). A checkout with no `.koyo/koyo.yml` has the empty environment (`docs/cloud.md`
//! 4.2): an empty `environment.sh`, and nothing to install or start. A script that fails says so
//! with the last of what it printed ([`ScriptFailed`]).

use koyo_incus::{Client, Config};
use koyo_place::Container;
use koyo_workspace_control::ContainerStep;

use super::setup::{self, environment_file};
use super::{DUE, INSTALL};
use crate::cloud::environment::yml::{self, KoyoYml};
use crate::cloud::exec::{container, login, plain};
use crate::cloud::prepare::WORKTREES;
use crate::service::Service;

/// The key a container keeps, in its configuration, when it last started as Incus says it
/// (`last_used_at`) once `start` has run for that start.
pub const STARTED: &str = "user.koyo.started";

/// A step that failed: why, and the last of what the script it ran printed, then said; empty for
/// a step that ran none.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScriptFailed {
    pub detail: String,
    pub output: String,
}

impl From<String> for ScriptFailed {
    fn from(detail: String) -> Self {
        ScriptFailed {
            detail,
            output: String::new(),
        }
    }
}

/// A script of `.koyo/koyo.yml`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Script {
    Install,
    Start,
}

impl Script {
    fn name(self) -> &'static str {
        match self {
            Script::Install => "install",
            Script::Start => "start",
        }
    }

    fn of(self, yml: KoyoYml) -> Option<String> {
        match self {
            Script::Install => yml.install,
            Script::Start => yml.start,
        }
    }
}

/// Makes the project's environment in `container` from the `.koyo/` of its checkout at
/// `checkout`: `nix print-dev-env` of it as a path, so files not yet committed count, run plain,
/// or nothing while it has no `.koyo/koyo.yml`; what it printed written beside the environment's
/// file, then moved over it.
pub fn develop(container: &Container, checkout: &str) -> Result<(), String> {
    let printed = match koyo_yml(container, checkout)? {
        Some(_) => {
            let nix = format!("{}/.nix-profile/bin/nix", container.home());
            let flake = format!("path:{checkout}/.koyo");
            plain(container, &[&nix, "print-dev-env", &flake], checkout)?
        }
        None => Vec::new(),
    };
    let file = environment_file(container);
    let beside = format!("{file}.new");
    (container.write(&beside, &printed, 0o644)).map_err(|error| error.to_string())?;
    plain(container, &["mv", "-f", "--", &beside, &file], "/").map(drop)
}

/// Runs `script` of the `.koyo/koyo.yml` of the checkout at `checkout` in `container`, in the
/// checkout, by bash in a login shell: done at once when it has no such file, or the file no such
/// script.
pub fn run(container: &Container, checkout: &str, script: Script) -> Result<(), ScriptFailed> {
    let Some(bytes) = koyo_yml(container, checkout)? else {
        return Ok(());
    };
    let Some(source) = script.of(yml::parse(&bytes)?) else {
        return Ok(());
    };
    let ran = login(container, &source, checkout)?;
    if ran.status == 0 {
        return Ok(());
    }
    let name = script.name();
    log::warn!(
        "{name} in {} exited with {}: {}",
        container.name(),
        ran.status,
        ran.output
    );
    Err(ScriptFailed {
        detail: format!("{name} exited with {}", ran.status),
        output: ran.output,
    })
}

/// What the `.koyo/koyo.yml` of the checkout at `checkout` in `container` holds; none when it has
/// none.
fn koyo_yml(container: &Container, checkout: &str) -> Result<Option<Vec<u8>>, String> {
    let file = format!("{checkout}/.koyo/koyo.yml");
    container.read(&file).map_err(|error| error.to_string())
}

/// Notes on the container `name`, of `client`'s project, that `start` ran for the start it last
/// had.
pub fn started(client: &Client, name: &str) -> Result<(), String> {
    let (instance, etag) = client.instance(name).map_err(|error| error.to_string())?;
    let config = Config::from([(STARTED.to_owned(), instance.last_used_at)]);
    (client.update_instance_config(name, &etag, &config)).map_err(|error| error.to_string())
}

/// Notes on the container `name`, of `client`'s project, that `install` ran there: it's due no
/// more.
fn installed(client: &Client, name: &str) -> Result<(), String> {
    let (_, etag) = client.instance(name).map_err(|error| error.to_string())?;
    let config = Config::from([(INSTALL.to_owned(), String::new())]);
    (client.update_instance_config(name, &etag, &config)).map_err(|error| error.to_string())
}

impl Service {
    /// Runs what runs each time the container `name` starts, in it: Koyo's files in its home,
    /// the project's environment from its checkout's `.koyo/`, `install` while it's due there,
    /// then due no more, and its `start`, noted as run for this start. `working` hears the step
    /// the row says as each begins: installing while `install` is due, then starting. What
    /// failed: that step, and why.
    pub(crate) fn start_sequence(
        &self,
        name: &str,
        working: &dyn Fn(ContainerStep),
    ) -> Result<(), (ContainerStep, String)> {
        let client = self.cloud.client(WORKTREES);
        let (instance, _) =
            (client.instance(name)).map_err(|error| (ContainerStep::Start, error.to_string()))?;
        let due = instance.config.get(INSTALL).is_some_and(|install| install == DUE);
        let mut step = if due {
            ContainerStep::Install
        } else {
            ContainerStep::Start
        };
        working(step);
        let at = |step| move |detail: String| (step, detail);
        let container = container(&client, &self.cloud.layout, name).map_err(at(step))?;
        let checkout = self.checkout_of(name);
        self.home_files(&container).map_err(at(step))?;
        develop(&container, &checkout).map_err(at(step))?;
        if due {
            run(&container, &checkout, Script::Install).map_err(|failed| at(step)(failed.detail))?;
            installed(&client, name).map_err(at(step))?;
            step = ContainerStep::Start;
            working(step);
        }
        run(&container, &checkout, Script::Start).map_err(|failed| at(step)(failed.detail))?;
        started(&client, name).map_err(at(step))
    }

    /// Writes Koyo's files in `container`'s home, as each start of it does: the terminal's
    /// resources, the profile, and the server copy's synced files.
    pub(crate) fn home_files(&self, container: &Container) -> Result<(), String> {
        setup::terminal(container)?;
        setup::profile(container, &self.host.data_dir)?;
        self.sync(container)
    }

    /// The checkout of the worktree whose container is `name`, in it.
    pub(crate) fn checkout_of(&self, name: &str) -> String {
        format!("{}/{name}", self.cloud.layout.work)
    }
}
