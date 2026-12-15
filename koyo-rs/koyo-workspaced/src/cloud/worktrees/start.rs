//! What runs each time a worktree's container starts (`docs/cloud.md` 3.5): its making's last
//! steps, and, once it's made, every later start's, the server's boot or **Restart Container**:
//!
//! 1. Koyo's files in its home (`setup`): the terminal's resources and the profile;
//! 2. the project's environment made from the checkout's own `.koyo/` ([`develop`]), so a change
//!    there reaches the container when it starts again, and never in between;
//! 3. the checkout's services, the services of the compose files its `services` names, brought
//!    up and ready (`docker compose -f <each> --progress json up --detach --wait`), what Compose
//!    says read as it goes (`compose`), then its `start`, each run in a login shell ([`run`]);
//! 4. its `processes`, each in a terminal of its own in the worktree, named after it, which the
//!    host's terminal daemon runs ([`Service::run_processes`]), then noted on the container as
//!    run for the start it last had ([`started`]).
//!
//! `install` runs the same way, once, as the container is made, or, for a container a move made,
//! at its keeper's first start, while it's due there ([`INSTALL`]). Each later start runs them
//! all again ([`Service::start_sequence`]), with the server copy's synced files among Koyo's
//! (`synced`). A checkout with no `.koyo/koyo.yml` has the empty environment (`docs/cloud.md`
//! 4.2): an empty `environment.sh`, and nothing to install or start. A part that fails says
//! which, with the last of what it printed ([`ScriptFailed`]).

use koyo_incus::{Client, Config};
use koyo_place::Container;
use koyo_workspace_control::{ContainerFailure, ContainerStep, Count, ProjectPart};

use super::setup::{self, environment_file};
use super::{DUE, INSTALL};
use crate::cloud::compose;
use crate::cloud::environment::yml;
use crate::cloud::exec::{OUTPUT, container, login, login_heard, plain, plain_heard, tail};
use crate::cloud::nix;
use crate::cloud::pace::Counting;
use crate::cloud::prepare::WORKTREES;
use crate::service::Service;

/// The key a container keeps, in its configuration, when it last started as Incus says it
/// (`last_used_at`) once `start` has run for that start.
pub const STARTED: &str = "user.koyo.started";

/// A step that failed: in Koyo's own work, why; or in what the checkout's `.koyo/` says to run,
/// its Nix, `install`, its services or `start`, which part, `part`, whichever step ran it, how it
/// ended, as `detail` says, and the last of what it printed, then said, which may be nothing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ScriptFailed {
    Koyo(String),
    Project {
        part: ProjectPart,
        detail: String,
        output: String,
    },
}

impl From<String> for ScriptFailed {
    fn from(why: String) -> Self {
        ScriptFailed::Koyo(why)
    }
}

impl ScriptFailed {
    /// Why, in a line: why Koyo's own work failed, or how a part of the project's ended.
    pub fn detail(self) -> String {
        match self {
            ScriptFailed::Koyo(why) => why,
            ScriptFailed::Project { detail, .. } => detail,
        }
    }
}

impl From<ScriptFailed> for ContainerFailure {
    /// What failed, as a worktree's row says it, which shows nothing of what it printed.
    fn from(failed: ScriptFailed) -> Self {
        match failed {
            ScriptFailed::Koyo(why) => ContainerFailure::Koyo { why },
            ScriptFailed::Project { part, detail, .. } => {
                ContainerFailure::Project { part, detail }
            }
        }
    }
}

/// What the project's part `part` runs, as what failed names it: "install exited with 1".
fn program(part: ProjectPart) -> &'static str {
    match part {
        ProjectPart::Nix => "nix print-dev-env",
        ProjectPart::Install => "install",
        ProjectPart::Services => "docker compose up",
        ProjectPart::Start => "start",
    }
}

/// A step `.koyo/koyo.yml` says how to take.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Script {
    /// `install`.
    Install,
    /// The services of the `services` files, brought up and ready.
    Services,
    /// `start`.
    Start,
}

impl Script {
    /// The steps `yml` names, in the order they're taken: the steps a making and a save plan
    /// after their container's.
    pub fn planned(yml: &yml::KoyoYml) -> Vec<Script> {
        let scripts = [Script::Install, Script::Services, Script::Start];
        scripts.into_iter().filter(|script| script.named(yml)).collect()
    }

    /// Whether `yml` names it: a script, or a compose file for the services.
    pub fn named(self, yml: &yml::KoyoYml) -> bool {
        match self {
            Script::Install => yml.install.is_some(),
            Script::Services => !yml.services.is_empty(),
            Script::Start => yml.start.is_some(),
        }
    }
}

/// Compose on the compose files `files` of a checkout, in order, as one project: `command` of
/// `docker compose -f <each>`.
pub fn compose<'a>(files: &'a [String], command: &[&'a str]) -> Vec<&'a str> {
    let mut argv = vec!["docker", "compose"];
    for file in files {
        argv.extend(["-f", file.as_str()]);
    }
    argv.extend(command);
    argv
}

/// Makes the project's environment in `container` from the `.koyo/` of its checkout at
/// `checkout`: `nix print-dev-env` of it as a path, so files not yet committed count, run plain,
/// or nothing while it has no `.koyo/koyo.yml`; what it printed written beside the environment's
/// file, then moved over it. Nix ending in failure is the project's, with what it said (`nix`).
pub fn develop(container: &Container, checkout: &str) -> Result<(), ScriptFailed> {
    let printed = match koyo_yml(container, checkout)? {
        Some(_) => print_dev_env(container, checkout)?,
        None => Vec::new(),
    };
    let file = environment_file(container);
    let beside = format!("{file}.new");
    (container.write(&beside, &printed, 0o644)).map_err(|error| error.to_string())?;
    let moved = plain(container, &["mv", "-f", "--", &beside, &file], "/");
    moved.map(drop).map_err(ScriptFailed::from)
}

/// What `nix print-dev-env` prints of the `.koyo/` of the checkout at `checkout` in `container`.
fn print_dev_env(container: &Container, checkout: &str) -> Result<Vec<u8>, ScriptFailed> {
    let nix = format!("{}/.nix-profile/bin/nix", container.home());
    let flake = format!("path:{checkout}/.koyo");
    let argv = [&nix, "print-dev-env", "--log-format", "internal-json", &flake];
    let mut log = nix::Log::default();
    let ran = plain_heard(container, &argv, checkout, &mut |line| log.read(line));
    match ran.map_err(ScriptFailed::Koyo)? {
        (0, printed) => Ok(printed),
        (status, _) => Err(ScriptFailed::Project {
            part: ProjectPart::Nix,
            detail: format!("{} exited with {status}", program(ProjectPart::Nix)),
            output: log.said().to_owned(),
        }),
    }
}

/// Takes `script`, the step the `.koyo/koyo.yml` of the checkout at `checkout` in `container`
/// says how to take, in the checkout, in a login shell, what the tool at work counts of it heard
/// by `heard` ([`take`]). What the file says ([`written`]).
pub fn run(
    container: &Container,
    checkout: &str,
    script: Script,
    heard: &dyn Fn(Option<Count>),
) -> Result<yml::KoyoYml, ScriptFailed> {
    let yml = written(container, checkout)?;
    take(container, checkout, script, &yml, heard)?;
    Ok(yml)
}

/// Takes `script` as `yml`, the `.koyo/koyo.yml` of the checkout at `checkout` in `container`,
/// says, in the checkout, in a login shell: the services of its `services` files brought up and
/// ready, what Compose counts as it pulls their images heard by `heard` ([`services`]), or a
/// script by bash. Done at once when the file doesn't name it.
pub fn take(
    container: &Container,
    checkout: &str,
    script: Script,
    yml: &yml::KoyoYml,
    heard: &dyn Fn(Option<Count>),
) -> Result<(), ScriptFailed> {
    let (part, source) = match script {
        Script::Install => (ProjectPart::Install, yml.install.as_deref()),
        Script::Start => (ProjectPart::Start, yml.start.as_deref()),
        Script::Services if yml.services.is_empty() => return Ok(()),
        Script::Services => return services(container, checkout, &yml.services, heard),
    };
    match source {
        Some(source) => run_part(container, checkout, part, &["bash", "-c", source]),
        None => Ok(()),
    }
}

/// Brings up the services of the compose files `files` of the checkout at `checkout` in
/// `container`, and readies them, in a login shell, Compose saying how it goes as JSON: how many
/// bytes its pulls have fetched of all they will heard by `heard` as that changes (`compose`),
/// and that nothing's counted once it's done. Compose ending in failure is the project's, with the
/// last of what it said.
fn services(
    container: &Container,
    checkout: &str,
    files: &[String],
    heard: &dyn Fn(Option<Count>),
) -> Result<(), ScriptFailed> {
    let up = compose(files, &["--progress", "json", "up", "--detach", "--wait"]);
    let mut log = compose::Log::default();
    let mut counting = Counting::to(heard);
    let ran = login_heard(container, &up, checkout, &mut |line| {
        if let Some(count) = log.read(line) {
            counting.counted(count);
        }
    });
    counting.done();
    match ran.map_err(ScriptFailed::Koyo)? {
        0 => Ok(()),
        status => {
            let said = tail(log.said().as_bytes(), OUTPUT);
            Err(failed_part(container, ProjectPart::Services, status, said))
        }
    }
}

/// Runs `argv`, the project's part `part`, in `container`, in the checkout at `checkout`, in a
/// login shell: what failed, as that part, and the last of what it printed.
fn run_part(
    container: &Container,
    checkout: &str,
    part: ProjectPart,
    argv: &[&str],
) -> Result<(), ScriptFailed> {
    let ran = login(container, argv, checkout)?;
    if ran.status == 0 {
        return Ok(());
    }
    Err(failed_part(container, part, ran.status, ran.output))
}

/// The project's part `part`, which ended in `container` as `status` says after it printed and
/// said `output`, failed: as the log notes it, and as the project's.
fn failed_part(
    container: &Container,
    part: ProjectPart,
    status: i32,
    output: String,
) -> ScriptFailed {
    let name = program(part);
    log::warn!("{name} in {} exited with {status}: {output}", container.name());
    ScriptFailed::Project {
        part,
        detail: format!("{name} exited with {status}"),
        output,
    }
}

/// What the `.koyo/koyo.yml` of the checkout at `checkout` in `container` says, the empty file's
/// when it has none.
pub fn written(container: &Container, checkout: &str) -> Result<yml::KoyoYml, String> {
    match koyo_yml(container, checkout)? {
        Some(bytes) => yml::parse(&bytes),
        None => Ok(yml::KoyoYml::default()),
    }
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
    /// Runs what runs each time the container `name` starts, in it: Koyo's files in its home, its
    /// door opened, the project's environment from its checkout's `.koyo/`, `install` while it's due there,
    /// then due no more, its services and `start`, and its processes, noted as run for this
    /// start. `working` hears the step the row says as each begins: installing while `install`
    /// is due, then starting, its services as they're brought up when it has any. What failed:
    /// that step, and how.
    pub(crate) fn start_sequence(
        &self,
        name: &str,
        working: &dyn Fn(ContainerStep),
    ) -> Result<(), (ContainerStep, ScriptFailed)> {
        let client = self.cloud.client(WORKTREES);
        let (instance, _) = (client.instance(name))
            .map_err(|error| (ContainerStep::Start, error.to_string().into()))?;
        let due = instance.config.get(INSTALL).is_some_and(|install| install == DUE);
        let mut step = if due {
            ContainerStep::Install
        } else {
            ContainerStep::Start
        };
        working(step);
        let at = |step| move |failed: ScriptFailed| (step, failed);
        let koyo = |step| move |why: String| (step, ScriptFailed::Koyo(why));
        let container = container(&client, &self.cloud.layout, name).map_err(koyo(step))?;
        let checkout = self.checkout_of(name);
        self.home_files(&container).map_err(koyo(step))?;
        self.open_door(name).map_err(koyo(step))?;
        let heard = |_| {};
        develop(&container, &checkout).map_err(at(step))?;
        let yml = written(&container, &checkout).map_err(koyo(step))?;
        if due {
            take(&container, &checkout, Script::Install, &yml, &heard).map_err(at(step))?;
            installed(&client, name).map_err(koyo(step))?;
        }
        for (script, said) in [
            (Script::Services, ContainerStep::Services),
            (Script::Start, ContainerStep::Start),
        ] {
            if script.named(&yml) && step != said {
                step = said;
                working(step);
            }
            take(&container, &checkout, script, &yml, &heard).map_err(at(step))?;
        }
        self.run_processes(name, &yml).map_err(koyo(step))?;
        started(&client, name).map_err(koyo(step))
    }

    /// Runs the processes `yml` names in the worktree whose container is `name`, each in a
    /// terminal of its own there: why it couldn't.
    pub(crate) fn run_processes(&self, name: &str, yml: &yml::KoyoYml) -> Result<(), String> {
        let processes: Vec<(&str, &str)> = (yml.processes.iter())
            .map(|(process, command)| (process.as_str(), command.as_str()))
            .collect();
        (self.terminals.run_processes(&self.folder_of(name), &processes))
            .map_err(|failure| failure.message)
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
