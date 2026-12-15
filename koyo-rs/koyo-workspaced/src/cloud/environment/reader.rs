//! `koyo workspace environment <checkout> <repository>`, the reader of what an agent has written
//! in a checkout's `.koyo/` and of what it makes of the project (`docs/cloud.md` 4.2 step 4),
//! which the workspace service runs in the worktree's container, one exec for the whole read
//! (`written`): each part read from the server would be an exec, or a file read, of its own
//! through Incus, a second or so each. It reads, as `koyo`, where the checkout is: the id of
//! `.koyo/`'s tree as it would be committed, in the container's repository at `repository`
//! through an index of Koyo's own (`Repo::environment_written`), once there's a
//! `.koyo/koyo.yml`; the nixpkgs branch `.koyo/flake.lock` pins; the package managers the project
//! installs its dependencies with, by the lockfiles the checkout tracks ([`LOCKFILES`]); the
//! services of the compose files its `.koyo/koyo.yml` (`yml`) names, once it reads, and until
//! then of the project's own compose file, which the checkout tracks at its root by one of
//! Compose's default names ([`COMPOSE`]), as `docker compose config` resolves them from a login
//! shell, as Koyo brings them up (`start::run`); the scripts and processes of its
//! `.koyo/koyo.yml`; and the name and version of each package the dev shell of `.koyo/flake.nix`
//! takes, as one `nix eval` of it run plain says them.
//!
//! It prints what it read as JSON, a line of it: the packages, which nix takes seconds to
//! evaluate where the rest takes a fraction of one, said first as being read, so what's cheap is
//! said at once, then all of it again once nix has said them. A file not there yet is
//! unwritten; a file that doesn't read, or what nix, git or Compose couldn't say, says why in
//! place of what it would say.

use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Write};
use std::path::Path;
use std::process::{Command, Stdio};

use koyo_git::{Place, Repo, tracked, tracked_named};
use koyo_workspace_control::{
    ComposeService, Dependency, KoyoYml, Nix, Package, Part, Written,
};
use serde::Deserialize;

use super::yml;
use crate::cloud::exec::failed;
use crate::cloud::worktrees::start::compose;

/// The words after Koyo's program's own that run it.
pub const READ: &str = "environment";

/// What `nix eval` prints: the name and version of each package the dev shell of the flake it's
/// given in [`FLAKE`] takes, as JSON; a version as null where the package has none.
const PACKAGES: &str = "let shell = (builtins.getFlake (builtins.getEnv \"KOYO_FLAKE\"))\
    .devShells.${builtins.currentSystem}.default; in \
    map (package: { name = package.pname or package.name; \
    version = if package ? version then toString package.version else null; }) \
    (shell.nativeBuildInputs ++ shell.buildInputs)";
/// The variable that gives `nix eval` the flake, so its path is never Nix's source.
const FLAKE: &str = "KOYO_FLAKE";
/// The input of the flake that is nixpkgs.
const NIXPKGS: &str = "nixpkgs";
/// The lockfiles the package managers install from, by name, each beside its manager's.
const LOCKFILES: [(&str, &str); 22] = [
    ("package-lock.json", "npm"),
    ("npm-shrinkwrap.json", "npm"),
    ("pnpm-lock.yaml", "pnpm"),
    ("yarn.lock", "Yarn"),
    ("bun.lock", "Bun"),
    ("bun.lockb", "Bun"),
    ("deno.lock", "Deno"),
    ("Cargo.lock", "Cargo"),
    ("go.sum", "Go"),
    ("uv.lock", "uv"),
    ("poetry.lock", "Poetry"),
    ("Pipfile.lock", "Pipenv"),
    ("pdm.lock", "PDM"),
    ("Gemfile.lock", "Bundler"),
    ("composer.lock", "Composer"),
    ("mix.lock", "Mix"),
    ("rebar.lock", "rebar3"),
    ("pubspec.lock", "pub"),
    ("packages.lock.json", "NuGet"),
    ("gradle.lockfile", "Gradle"),
    ("Package.resolved", "SwiftPM"),
    ("stack.yaml.lock", "Stack"),
];
/// The names Compose finds a project's compose file by, at the root of its checkout, when it's
/// given none.
const COMPOSE: [&str; 4] = [
    "compose.yaml",
    "compose.yml",
    "docker-compose.yaml",
    "docker-compose.yml",
];

/// Reads what the checkout and the container's repository `args` name have written, printing
/// each line of it as it's known; `koyo`'s home is its `HOME`.
pub fn main(mut args: impl Iterator<Item = String>) -> Result<(), String> {
    let (Some(checkout), Some(repository), None) = (args.next(), args.next(), args.next()) else {
        return Err(format!("usage: {READ} <checkout> <repository>"));
    };
    let home = koyo_daemon::env_path("HOME")
        .map_err(|refused| refused.to_string())?
        .ok_or("HOME isn't set")?;
    let mut out = io::stdout().lock();
    let place = (Path::new(&checkout), Path::new(&repository), home.as_path());
    read(place, &mut |written| say(&mut out, written))
}

/// Writes `written` to `out` as a line of JSON, at once.
fn say(out: &mut impl Write, written: &Written) -> Result<(), String> {
    let line = serde_json::to_string(written).map_err(|error| error.to_string())?;
    writeln!(out, "{line}")
        .and_then(|()| out.flush())
        .map_err(|error| format!("Couldn't say what's written: {error}"))
}

/// Reads what the checkout at `checkout`, of the repository at `repository`, has written, `home`
/// being `koyo`'s home, telling `said` all of it each time more is known: once, or, with a flake,
/// first with its packages being read, then with them.
pub fn read(
    (checkout, repository, home): (&Path, &Path, &Path),
    said: &mut dyn FnMut(&Written) -> Result<(), String>,
) -> Result<(), String> {
    let place = Place::Here;
    let tree = Repo::open(&place, repository)
        .and_then(|repository| repository.environment_written(checkout))
        .map_err(|error| error.message)?;
    let koyo = checkout.join(".koyo");
    let parsed = match fs::read(koyo.join("koyo.yml")) {
        Ok(bytes) => part(yml::parse(&bytes)),
        Err(error) => unread(".koyo/koyo.yml", &error),
    };
    let services = match &parsed {
        Part::Read(yml) => services((checkout, home), &yml.services),
        Part::Unwritten | Part::Reading | Part::Unread { .. } => own_services(checkout, home),
    };
    let packages = match koyo.join("flake.nix").try_exists() {
        Ok(true) => Part::Reading,
        Ok(false) => Part::Unwritten,
        Err(error) => unread(".koyo/flake.nix", &error),
    };
    let mut written = Written {
        tree,
        nix: Nix {
            nixpkgs: nixpkgs(&koyo),
            packages,
        },
        dependencies: dependencies(checkout),
        services,
        yml: match parsed {
            Part::Read(yml::KoyoYml {
                install,
                start,
                processes,
                ..
            }) => Part::Read(KoyoYml {
                install,
                start,
                processes: (processes.into_iter())
                    .map(|(name, command)| (name.as_str().to_owned(), command))
                    .collect(),
            }),
            Part::Unwritten => Part::Unwritten,
            Part::Reading => Part::Reading,
            Part::Unread { why } => Part::Unread { why },
        },
    };
    said(&written)?;
    if written.nix.packages == Part::Reading {
        written.nix.packages = evaluated(checkout, home);
        said(&written)?;
    }
    Ok(())
}

/// A file, `name` in the checkout, that couldn't be read as `error` says: unwritten while it
/// isn't there.
fn unread<T>(name: &str, error: &io::Error) -> Part<T> {
    if error.kind() == io::ErrorKind::NotFound {
        Part::Unwritten
    } else {
        Part::Unread {
            why: format!("{name} doesn't read: {error}"),
        }
    }
}

/// The nixpkgs branch the `flake.lock` in the `.koyo/` at `koyo` pins; unwritten while there's
/// none; or why it couldn't be read.
fn nixpkgs(koyo: &Path) -> Part<String> {
    match fs::read(koyo.join("flake.lock")) {
        Ok(lock) => part(branch(&lock)),
        Err(error) => unread(".koyo/flake.lock", &error),
    }
}

/// A flake's lock, as far as the branch its input nixpkgs follows.
#[derive(Deserialize)]
struct Lock {
    nodes: BTreeMap<String, LockNode>,
    root: String,
}

#[derive(Deserialize)]
struct LockNode {
    #[serde(default)]
    inputs: BTreeMap<String, serde_json::Value>,
    original: Option<Original>,
}

#[derive(Deserialize)]
struct Original {
    #[serde(rename = "ref")]
    branch: Option<String>,
}

/// The branch the flake's input nixpkgs follows, as the flake's lock `lock` says it.
fn branch(lock: &[u8]) -> Result<String, String> {
    let lock: Lock = serde_json::from_slice(lock)
        .map_err(|error| format!(".koyo/flake.lock doesn't read: {error}"))?;
    let node = (lock.nodes.get(&lock.root))
        .and_then(|root| root.inputs.get(NIXPKGS))
        .and_then(serde_json::Value::as_str)
        .and_then(|name| lock.nodes.get(name))
        .ok_or_else(|| format!(".koyo/flake.lock has no input {NIXPKGS}"))?;
    (node.original.as_ref())
        .and_then(|original| original.branch.clone())
        .ok_or_else(|| format!(".koyo/flake.lock pins {NIXPKGS} to no branch"))
}

/// The packages the dev shell of the flake in the `.koyo/` of the checkout at `checkout` takes,
/// as `nix eval`, in `home`'s profile, says them; or why it couldn't.
fn evaluated(checkout: &Path, home: &Path) -> Part<Vec<Package>> {
    let nix = home.join(".nix-profile/bin/nix");
    let mut command = Command::new(&nix);
    command
        .args(["eval", "--json", "--impure", "--expr", PACKAGES])
        .env(FLAKE, format!("path:{}/.koyo", checkout.display()))
        .current_dir(checkout);
    part(printed(&mut command, &nix.to_string_lossy()).and_then(|printed| {
        serde_json::from_slice(&printed)
            .map_err(|error| format!("nix eval printed no list of packages: {error}"))
    }))
}

/// The package managers the checkout at `checkout` installs its dependencies with, by the
/// lockfiles it tracks; or why they couldn't be found.
fn dependencies(checkout: &Path) -> Part<Vec<Dependency>> {
    let names = LOCKFILES.map(|(name, _)| name);
    let found = tracked_named(&Place::Here, checkout, &names).map_err(|error| error.message);
    part(found.map(managers))
}

/// Each of `lockfiles`, paths in a checkout, beside the package manager that installs from it.
fn managers(lockfiles: Vec<String>) -> Vec<Dependency> {
    (lockfiles.into_iter())
        .filter_map(|lockfile| {
            let name = lockfile.rsplit('/').next().unwrap_or(&lockfile);
            let (_, manager) = LOCKFILES.iter().find(|(known, _)| *known == name)?;
            Some(Dependency {
                manager: (*manager).to_owned(),
                lockfile,
            })
        })
        .collect()
}

/// The services of the compose files `files` of the checkout at `checkout`, `home` being
/// `koyo`'s, as `docker compose config` resolves them; none for none.
fn services((checkout, home): (&Path, &Path), files: &[String]) -> Part<Vec<ComposeService>> {
    if files.is_empty() {
        return Part::Read(Vec::new());
    }
    configured((checkout, home), files)
}

/// The services of the project's own compose file, which the checkout at `checkout` tracks at
/// its root by one of Compose's default names, as `docker compose config` resolves the one
/// Compose finds there, `home` being `koyo`'s; none while it tracks none.
fn own_services(checkout: &Path, home: &Path) -> Part<Vec<ComposeService>> {
    match tracked(&Place::Here, checkout, &COMPOSE) {
        Ok(found) if found.is_empty() => Part::Read(Vec::new()),
        Ok(_) => configured((checkout, home), &[]),
        Err(error) => Part::Unread { why: error.message },
    }
}

/// The services of the compose files `files` of the checkout at `checkout`, or, with none, of the
/// one Compose finds there itself, as `docker compose config` resolves them from a login shell
/// of `koyo`'s, whose home is `home`.
fn configured((checkout, home): (&Path, &Path), files: &[String]) -> Part<Vec<ComposeService>> {
    let argv = koyo_place::login_here(&compose(files, &["config", "--format", "json"]));
    let mut command = Command::new(&argv[0]);
    command.args(&argv[1..]).env("HOME", home).current_dir(checkout);
    part(printed(&mut command, "docker").and_then(|printed| resolved(&printed)))
}

/// A project as `docker compose config` prints it, as far as its services.
#[derive(Deserialize)]
struct Project {
    #[serde(default)]
    services: BTreeMap<String, Service>,
}

#[derive(Deserialize)]
struct Service {
    image: Option<String>,
    #[serde(default)]
    ports: Vec<Port>,
}

#[derive(Deserialize)]
struct Port {
    published: Option<String>,
    protocol: Option<String>,
}

/// The services `printed`, a project `docker compose config --format json` printed, runs, by
/// name: each one's image and the ports it publishes.
fn resolved(printed: &[u8]) -> Result<Vec<ComposeService>, String> {
    let project: Project = serde_json::from_slice(printed)
        .map_err(|error| format!("docker compose config printed no project: {error}"))?;
    Ok((project.services.into_iter())
        .map(|(name, service)| ComposeService {
            name,
            image: service.image,
            ports: (service.ports.into_iter())
                .filter_map(|port| {
                    let published = port.published?;
                    Some(match port.protocol.as_deref() {
                        None | Some("tcp") => published,
                        Some(protocol) => format!("{published}/{protocol}"),
                    })
                })
                .collect(),
        })
        .collect())
}

/// Runs `command`, the program `program`, its input empty, to its end: what it printed, or, when
/// it failed, what it said, as a failure in a container says it.
fn printed(command: &mut Command, program: &str) -> Result<Vec<u8>, String> {
    let ran = (command.stdin(Stdio::null()).output())
        .map_err(|error| format!("Couldn't run {program}: {error}"))?;
    if ran.status.success() {
        return Ok(ran.stdout);
    }
    let status = ran.status.code().map_or_else(|| ran.status.to_string(), |code| code.to_string());
    Err(failed(program, status, &ran.stderr))
}

fn part<T>(result: Result<T, String>) -> Part<T> {
    match result {
        Ok(value) => Part::Read(value),
        Err(why) => Part::Unread { why },
    }
}

#[cfg(test)]
mod tests;
