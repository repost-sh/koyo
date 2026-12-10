//! What an agent has written in a checkout's `.koyo/` (`docs/cloud.md` 4.2 step 4), and what it
//! makes of the project, as the Environment panel shows it, each part as soon as it's there: the
//! id of its tree as it would be committed, read in the container's repository through an index
//! of Koyo's own (`Repo::environment_written`), once there's a `.koyo/koyo.yml`; what Nix gives,
//! the nixpkgs branch `.koyo/flake.lock` pins and the name and version of each package the dev
//! shell of `.koyo/flake.nix` takes, as one `nix eval` of it says them, run plain in the
//! checkout; the package managers the project installs its dependencies with, by the lockfiles
//! the checkout tracks ([`LOCKFILES`]); the services of the compose files its `.koyo/koyo.yml`
//! (`yml`) names, once it reads, and until then of the project's own compose file, which the
//! checkout tracks at its root by one of Compose's default names ([`COMPOSE`]), as
//! `docker compose config` resolves them in a login shell, as Koyo brings them up
//! (`start::run`); and the scripts of its `.koyo/koyo.yml`. A file not there yet is unwritten; a
//! file that doesn't read, or what nix, git or Compose couldn't say, says why in place of what it
//! would say.

use std::collections::BTreeMap;
use std::path::Path;

use koyo_git::{Repo, exists, tracked, tracked_named};
use koyo_place::{Config, Container, Layout, Place};
use koyo_workspace_control::{
    ComposeService, Dependency, KoyoYml, Nix, Package, Part, Written,
};
use serde::Deserialize;

use super::yml;
use crate::cloud::exec::{login_printed, plain_given};
use crate::cloud::worktrees::start::compose;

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

/// What the checkout at `checkout` in `container`, laid out as `layout` says, has written in
/// `.koyo/`, and what it makes of the project.
pub fn written(container: &Container, layout: &Layout, checkout: &str) -> Result<Written, String> {
    let place = Place::Container(container.clone());
    let repository = Repo::open(&place, Path::new(&layout.repository()))
        .map_err(|error| error.message)?;
    let tree = (repository.environment_written(Path::new(checkout)))
        .map_err(|error| error.message)?;
    let file = format!("{checkout}/.koyo/koyo.yml");
    let parsed = match container.read(&file).map_err(|error| error.to_string())? {
        Some(bytes) => read(yml::parse(&bytes)),
        None => Part::Unwritten,
    };
    let services = match &parsed {
        Part::Read(yml) => services(container, checkout, &yml.services),
        Part::Unwritten | Part::Unread { .. } => own_services(container, &place, checkout),
    };
    Ok(Written {
        tree,
        nix: Nix {
            nixpkgs: nixpkgs(container, checkout),
            packages: packages(container, &place, checkout),
        },
        dependencies: dependencies(&place, checkout),
        services,
        yml: match parsed {
            Part::Read(yml::KoyoYml { install, start, .. }) => {
                Part::Read(KoyoYml { install, start })
            }
            Part::Unwritten => Part::Unwritten,
            Part::Unread { why } => Part::Unread { why },
        },
    })
}

/// The nixpkgs branch the `.koyo/flake.lock` of the checkout at `checkout` in `container` pins;
/// unwritten while there's none; or why it couldn't be read.
fn nixpkgs(container: &Container, checkout: &str) -> Part<String> {
    let file = format!("{checkout}/.koyo/flake.lock");
    match container.read(&file) {
        Ok(Some(lock)) => read(branch(&lock)),
        Ok(None) => Part::Unwritten,
        Err(error) => Part::Unread {
            why: error.to_string(),
        },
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

/// The packages the dev shell of the flake in the `.koyo/` of the checkout at `checkout` in
/// `container`, in `place`, takes, as `nix eval` says them; unwritten while there's no
/// `.koyo/flake.nix`; or why it couldn't.
fn packages(container: &Container, place: &Place, checkout: &str) -> Part<Vec<Package>> {
    let flake = format!("{checkout}/.koyo/flake.nix");
    match exists(place, Path::new(&flake)) {
        Ok(true) => {}
        Ok(false) => return Part::Unwritten,
        Err(error) => return Part::Unread { why: error.message },
    }
    let nix = format!("{}/.nix-profile/bin/nix", container.home());
    let argv = [nix.as_str(), "eval", "--json", "--impure", "--expr", PACKAGES];
    let environment = Config::from([(FLAKE.to_owned(), format!("path:{checkout}/.koyo"))]);
    read(plain_given(container, &argv, checkout, (&environment, &[])).and_then(|printed| {
        serde_json::from_slice(&printed)
            .map_err(|error| format!("nix eval printed no list of packages: {error}"))
    }))
}

/// The package managers the checkout at `checkout`, in `place`, installs its dependencies with,
/// by the lockfiles it tracks; or why they couldn't be found.
fn dependencies(place: &Place, checkout: &str) -> Part<Vec<Dependency>> {
    let names = LOCKFILES.map(|(name, _)| name);
    let found = tracked_named(place, Path::new(checkout), &names).map_err(|error| error.message);
    read(found.map(managers))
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

/// The services of the compose files `files` of the checkout at `checkout` in `container`, as
/// `docker compose config` resolves them; none for none.
fn services(container: &Container, checkout: &str, files: &[String]) -> Part<Vec<ComposeService>> {
    if files.is_empty() {
        return Part::Read(Vec::new());
    }
    configured(container, checkout, files)
}

/// The services of the project's own compose file, which the checkout at `checkout` in
/// `container`, in `place`, tracks at its root by one of Compose's default names, as
/// `docker compose config` resolves the one Compose finds there; none while it tracks none.
fn own_services(container: &Container, place: &Place, checkout: &str) -> Part<Vec<ComposeService>> {
    match tracked(place, Path::new(checkout), &COMPOSE) {
        Ok(found) if found.is_empty() => Part::Read(Vec::new()),
        Ok(_) => configured(container, checkout, &[]),
        Err(error) => Part::Unread { why: error.message },
    }
}

/// The services of the compose files `files` of the checkout at `checkout` in `container`, or,
/// with none, of the one Compose finds there itself, as `docker compose config` resolves them in
/// a login shell.
fn configured(
    container: &Container,
    checkout: &str,
    files: &[String],
) -> Part<Vec<ComposeService>> {
    let config = compose(files, &["config", "--format", "json"]);
    read(login_printed(container, &config, checkout).and_then(|printed| resolved(&printed)))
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

fn read<T>(result: Result<T, String>) -> Part<T> {
    match result {
        Ok(value) => Part::Read(value),
        Err(why) => Part::Unread { why },
    }
}

#[cfg(test)]
mod tests;
