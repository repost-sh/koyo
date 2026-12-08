//! What runs each time a worktree's container starts (`docs/cloud.md` 3.5): its making's last
//! steps, and, once it's made, every later start's, the server's boot or **Restart Container**:
//!
//! 1. Koyo's files in its home (`setup`): the terminal's resources and the profile;
//! 2. the project's environment made from the checkout's own `.koyo/` ([`develop`]), so a change
//!    there reaches the container when it starts again, and never in between;
//! 3. the checkout's `start` run in a login shell ([`run`]), then noted on the container as run
//!    for the start it last had ([`started`]).
//!
//! `install` runs the same way, once, as the container is made.

use koyo_incus::Client;
use koyo_place::Container;

use super::setup::environment_file;
use crate::cloud::environment::yml::{self, KoyoYml};
use crate::cloud::exec::{login, plain};

/// The key a container keeps, in its configuration, when it last started as Incus says it
/// (`last_used_at`) once `start` has run for that start.
pub const STARTED: &str = "user.koyo.started";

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
/// what it printed written beside the environment's file, then moved over it.
pub fn develop(container: &Container, checkout: &str) -> Result<(), String> {
    let nix = format!("{}/.nix-profile/bin/nix", container.home());
    let flake = format!("path:{checkout}/.koyo");
    let printed = plain(container, &[&nix, "print-dev-env", &flake], checkout)?;
    let file = environment_file(container);
    let beside = format!("{file}.new");
    (container.write(&beside, &printed, 0o644)).map_err(|error| error.to_string())?;
    plain(container, &["mv", "-f", "--", &beside, &file], "/").map(drop)
}

/// Runs `script` of the `.koyo/koyo.yml` of the checkout at `checkout` in `container`, in the
/// checkout, by bash in a login shell: done at once when the file has none.
pub fn run(container: &Container, checkout: &str, script: Script) -> Result<(), String> {
    let file = format!("{checkout}/.koyo/koyo.yml");
    let bytes = (container.read(&file))
        .map_err(|error| error.to_string())?
        .ok_or_else(|| format!("{checkout} has no .koyo/koyo.yml."))?;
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
        ran.said
    );
    Err(format!("{name} exited with {}", ran.status))
}

/// Notes on the container `name`, of `client`'s project, that `start` ran for the start it last
/// had.
pub fn started(client: &Client, name: &str) -> Result<(), String> {
    let (instance, etag) = client.instance(name).map_err(|error| error.to_string())?;
    let config = koyo_incus::Config::from([(STARTED.to_owned(), instance.last_used_at)]);
    (client.update_instance_config(name, &etag, &config)).map_err(|error| error.to_string())
}
