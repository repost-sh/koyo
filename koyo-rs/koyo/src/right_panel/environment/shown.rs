//! What the Environment panel shows of what's written (`docs/cloud.md` 6.3): its sections in
//! order, each a heading over short rows, a name and then, muted, what it is, the way Settings
//! rows read: Nix, the nixpkgs branch its lock pins and each package with its version;
//! Dependencies, each package manager with its lockfile; Services, each with its image and
//! ports; then Install and Start, each its script as written. A section with nothing in it
//! doesn't show, and a part that couldn't be read says why in its place. A project that needs
//! nothing installed or started is said so in one line instead.

use koyo_workspace_control::{ComposeService, KoyoYml, Read, Written};

/// What the panel shows of what's written.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Shown<'a> {
    /// Each section with something in it, in order.
    Sections(Vec<Section<'a>>),
    /// "monorepo needs nothing installed or started."
    Nothing(String),
}

/// A section: its heading, and its rows.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Section<'a> {
    pub heading: &'static str,
    pub rows: Vec<Row<'a>>,
}

/// A row of a section.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Row<'a> {
    /// A name, then what it is, muted: a version, a lockfile, an image and its ports.
    Named { name: &'a str, detail: Option<String> },
    /// A script, as written.
    Code(&'a str),
    /// Why a part couldn't be read.
    Unread(&'a str),
}

/// What the panel shows of `written`, of the project called `project`.
pub(crate) fn shown<'a>(written: &'a Written, project: &str) -> Shown<'a> {
    if needs_nothing(written) {
        return Shown::Nothing(format!("{project} needs nothing installed or started."));
    }
    let mut sections = vec![nix(written), dependencies(written)];
    match &written.yml {
        Read::Read(yml) => sections.extend(koyo_yml(yml)),
        Read::Unread { why } => sections.push(section("koyo.yml", vec![Row::Unread(why)])),
    }
    Shown::Sections(sections.into_iter().filter(|section| !section.rows.is_empty()).collect())
}

/// Whether `written` says the project needs nothing: every part read, and none with anything in
/// it.
fn needs_nothing(written: &Written) -> bool {
    let nothing_to_run = |yml: &KoyoYml| {
        empty(&yml.services) && yml.install.is_none() && yml.start.is_none()
    };
    matches!(written.nix.nixpkgs, Read::Read(_))
        && empty(&written.nix.packages)
        && empty(&written.dependencies)
        && matches!(&written.yml, Read::Read(yml) if nothing_to_run(yml))
}

/// Whether `read` is read, and has nothing in it.
fn empty<T>(read: &Read<Vec<T>>) -> bool {
    matches!(read, Read::Read(list) if list.is_empty())
}

/// Nix: the nixpkgs branch, then each package and its version; nothing while the dev shell takes
/// no package and both read.
fn nix(written: &Written) -> Section<'_> {
    let nix = &written.nix;
    if empty(&nix.packages) && matches!(nix.nixpkgs, Read::Read(_)) {
        return section("Nix", Vec::new());
    }
    let nixpkgs = match &nix.nixpkgs {
        Read::Read(branch) => named("nixpkgs", Some(branch.clone())),
        Read::Unread { why } => Row::Unread(why),
    };
    let mut rows = vec![nixpkgs];
    match &nix.packages {
        Read::Read(packages) => rows.extend(
            (packages.iter()).map(|package| named(&package.name, package.version.clone())),
        ),
        Read::Unread { why } => rows.push(Row::Unread(why)),
    }
    section("Nix", rows)
}

/// Dependencies: each package manager and its lockfile.
fn dependencies(written: &Written) -> Section<'_> {
    let rows = match &written.dependencies {
        Read::Read(dependencies) => (dependencies.iter())
            .map(|dependency| named(&dependency.manager, Some(dependency.lockfile.clone())))
            .collect(),
        Read::Unread { why } => vec![Row::Unread(why)],
    };
    section("Dependencies", rows)
}

/// Services, each with its image and ports; then Install and Start, where written.
fn koyo_yml(yml: &KoyoYml) -> [Section<'_>; 3] {
    let services = match &yml.services {
        Read::Read(services) => services.iter().map(service).collect(),
        Read::Unread { why } => vec![Row::Unread(why)],
    };
    [
        section("Services", services),
        section("Install", script(yml.install.as_deref())),
        section("Start", script(yml.start.as_deref())),
    ]
}

/// A service, then its image and the ports it publishes: "postgres:16 · 5432".
fn service(service: &ComposeService) -> Row<'_> {
    let ports = (!service.ports.is_empty()).then(|| service.ports.join(", "));
    let said: Vec<String> = service.image.iter().cloned().chain(ports).collect();
    named(&service.name, (!said.is_empty()).then(|| said.join(" · ")))
}

/// A script's one row, as written; none where it isn't.
fn script(script: Option<&str>) -> Vec<Row<'_>> {
    script.map(Row::Code).into_iter().collect()
}

fn named(name: &str, detail: Option<String>) -> Row<'_> {
    Row::Named { name, detail }
}

fn section<'a>(heading: &'static str, rows: Vec<Row<'a>>) -> Section<'a> {
    Section { heading, rows }
}
