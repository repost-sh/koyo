//! A project's environment as the wire says it: what a checkout's `.koyo/` holds, part by part as
//! it's read, and its save.

use koyo_proto::workspace::v1 as pb;

use super::cloud::project_part;
use super::{Invalid, known, required};
use crate::environment::{
    ComposeService, Dependency, Environment, KoyoYml, Nix, Package, Part, Save, SaveFailure,
    SaveStep, Written,
};

impl From<Environment> for pb::FollowEnvironmentResponse {
    fn from(environment: Environment) -> Self {
        pb::FollowEnvironmentResponse {
            written: Some(environment.written.into()),
            save: Some(environment.save.into()),
        }
    }
}

impl TryFrom<pb::FollowEnvironmentResponse> for Environment {
    type Error = Invalid;

    fn try_from(environment: pb::FollowEnvironmentResponse) -> Result<Self, Invalid> {
        Ok(Environment {
            written: required(environment.written, "what's written")?.try_into()?,
            save: required(environment.save, "the save")?.try_into()?,
        })
    }
}

impl From<Written> for pb::Written {
    fn from(written: Written) -> Self {
        pb::Written {
            tree: written.tree,
            nix: Some(pb::Nix {
                nixpkgs: Some(written.nix.nixpkgs.into()),
                packages: Some(written.nix.packages.into()),
            }),
            dependencies: Some(written.dependencies.into()),
            services: Some(written.services.into()),
            yml: Some(written.yml.into()),
        }
    }
}

impl TryFrom<pb::Written> for Written {
    type Error = Invalid;

    fn try_from(written: pb::Written) -> Result<Self, Invalid> {
        let nix = required(written.nix, "what Nix gives")?;
        Ok(Written {
            tree: written.tree,
            nix: Nix {
                nixpkgs: required(nix.nixpkgs, "nixpkgs")?.try_into()?,
                packages: required(nix.packages, "the packages")?.try_into()?,
            },
            dependencies: required(written.dependencies, "the dependencies")?.try_into()?,
            services: required(written.services, "the services")?.try_into()?,
            yml: required(written.yml, "koyo.yml")?.try_into()?,
        })
    }
}

/// A part not read yet, as the wire numbers it.
fn unfinished<T>(number: i32) -> Result<Part<T>, Invalid> {
    known(number, "a part not read", |number| {
        match pb::Unfinished::try_from(number).ok()? {
            pb::Unfinished::Unwritten => Some(Part::Unwritten),
            pb::Unfinished::Reading => Some(Part::Reading),
            pb::Unfinished::Unspecified => None,
        }
    })
}

/// The conversions of a part of what's written, `Part<value>`, and its message on the wire,
/// `pb::wire`, whose oneof is in `pb::module`: what's read goes into the wire by `into` and comes
/// out of it by `read`.
macro_rules! part {
    ($wire:ident, $module:ident, $value:ty, $name:literal, $into:expr, $read:expr) => {
        impl From<Part<$value>> for pb::$wire {
            fn from(part: Part<$value>) -> Self {
                use pb::$module::Part as Wire;
                let part = match part {
                    Part::Read(value) => Wire::Read(($into)(value)),
                    Part::Unwritten => Wire::Unfinished(pb::Unfinished::Unwritten.into()),
                    Part::Reading => Wire::Unfinished(pb::Unfinished::Reading.into()),
                    Part::Unread { why } => Wire::Unread(why),
                };
                pb::$wire { part: Some(part) }
            }
        }

        impl TryFrom<pb::$wire> for Part<$value> {
            type Error = Invalid;

            fn try_from(part: pb::$wire) -> Result<Self, Invalid> {
                use pb::$module::Part as Wire;
                Ok(match required(part.part, $name)? {
                    Wire::Read(value) => Part::Read(($read)(value)?),
                    Wire::Unfinished(number) => unfinished(number)?,
                    Wire::Unread(why) => Part::Unread { why },
                })
            }
        }
    };
}

part!(
    NixpkgsPart,
    nixpkgs_part,
    String,
    "nixpkgs",
    |branch| branch,
    Ok::<_, Invalid>
);

part!(
    PackagesPart,
    packages_part,
    Vec<Package>,
    "the packages",
    |packages: Vec<Package>| pb::packages_part::Packages {
        packages: (packages.into_iter())
            .map(|package| pb::Package {
                name: package.name,
                version: package.version,
            })
            .collect(),
    },
    |read: pb::packages_part::Packages| Ok::<_, Invalid>(
        (read.packages.into_iter())
            .map(|package| Package {
                name: package.name,
                version: package.version,
            })
            .collect()
    )
);

part!(
    DependenciesPart,
    dependencies_part,
    Vec<Dependency>,
    "the dependencies",
    |dependencies: Vec<Dependency>| pb::dependencies_part::Dependencies {
        dependencies: (dependencies.into_iter())
            .map(|dependency| pb::Dependency {
                manager: dependency.manager,
                lockfile: dependency.lockfile,
            })
            .collect(),
    },
    |read: pb::dependencies_part::Dependencies| Ok::<_, Invalid>(
        (read.dependencies.into_iter())
            .map(|dependency| Dependency {
                manager: dependency.manager,
                lockfile: dependency.lockfile,
            })
            .collect()
    )
);

part!(
    ServicesPart,
    services_part,
    Vec<ComposeService>,
    "the services",
    |services: Vec<ComposeService>| pb::services_part::Services {
        services: (services.into_iter())
            .map(|service| pb::ComposeService {
                name: service.name,
                image: service.image,
                ports: service.ports,
            })
            .collect(),
    },
    |read: pb::services_part::Services| Ok::<_, Invalid>(
        (read.services.into_iter())
            .map(|service| ComposeService {
                name: service.name,
                image: service.image,
                ports: service.ports,
            })
            .collect()
    )
);

part!(
    KoyoYmlPart,
    koyo_yml_part,
    KoyoYml,
    "koyo.yml",
    |yml: KoyoYml| pb::KoyoYml {
        install: yml.install,
        start: yml.start,
        processes: yml.processes.into_iter().collect(),
    },
    |read: pb::KoyoYml| Ok::<_, Invalid>(KoyoYml {
        install: read.install,
        start: read.start,
        processes: read.processes.into_iter().collect(),
    })
);

impl From<Save> for pb::Save {
    fn from(save: Save) -> Self {
        use pb::save::{Failed, Kind, Plain, Saving};
        let kind = match save {
            Save::Unsaved => Kind::Plain(Plain::Unsaved.into()),
            Save::Saving { done, step, pace } => Kind::Saving(Saving {
                done: save_steps(done),
                step: pb::SaveStep::from(step).into(),
                pace: Some(pace.into()),
            }),
            Save::Saved => Kind::Plain(Plain::Saved.into()),
            Save::Failed {
                done,
                step,
                failure,
            } => Kind::Failed(Failed {
                done: save_steps(done),
                step: pb::SaveStep::from(step).into(),
                failure: Some(failure.into()),
            }),
        };
        pb::Save { kind: Some(kind) }
    }
}

impl TryFrom<pb::Save> for Save {
    type Error = Invalid;

    fn try_from(save: pb::Save) -> Result<Self, Invalid> {
        use pb::save::{Kind, Plain};
        Ok(match required(save.kind, "a save's kind")? {
            Kind::Plain(plain) => known(plain, "a save", |plain| {
                match Plain::try_from(plain).ok()? {
                    Plain::Unsaved => Some(Save::Unsaved),
                    Plain::Saved => Some(Save::Saved),
                    Plain::Unspecified => None,
                }
            })?,
            Kind::Saving(saving) => Save::Saving {
                done: read_save_steps(&saving.done)?,
                step: save_step(saving.step)?,
                pace: required(saving.pace, "a step's pace")?.into(),
            },
            Kind::Failed(failed) => Save::Failed {
                done: read_save_steps(&failed.done)?,
                step: save_step(failed.step)?,
                failure: required(failed.failure, "what failed")?.try_into()?,
            },
        })
    }
}

impl From<SaveFailure> for pb::SaveFailure {
    fn from(failure: SaveFailure) -> Self {
        use pb::save_failure::{By, Project};
        let by = match failure {
            SaveFailure::Koyo { why } => By::Koyo(why),
            SaveFailure::Project {
                part,
                detail,
                output,
            } => By::Project(Project {
                part: pb::ProjectPart::from(part).into(),
                detail,
                output,
            }),
        };
        pb::SaveFailure { by: Some(by) }
    }
}

impl TryFrom<pb::SaveFailure> for SaveFailure {
    type Error = Invalid;

    fn try_from(failure: pb::SaveFailure) -> Result<Self, Invalid> {
        use pb::save_failure::By;
        Ok(match required(failure.by, "whose work failed")? {
            By::Koyo(why) => SaveFailure::Koyo { why },
            By::Project(project) => SaveFailure::Project {
                part: project_part(project.part)?,
                detail: project.detail,
                output: project.output,
            },
        })
    }
}

impl From<SaveStep> for pb::SaveStep {
    fn from(step: SaveStep) -> Self {
        match step {
            SaveStep::Environment => pb::SaveStep::Environment,
            SaveStep::Container => pb::SaveStep::Container,
            SaveStep::Install => pb::SaveStep::Install,
            SaveStep::Services => pb::SaveStep::Services,
            SaveStep::Start => pb::SaveStep::Start,
            SaveStep::Branch => pb::SaveStep::Branch,
        }
    }
}

fn save_steps(steps: Vec<SaveStep>) -> Vec<i32> {
    (steps.into_iter())
        .map(|step| pb::SaveStep::from(step).into())
        .collect()
}

fn read_save_steps(steps: &[i32]) -> Result<Vec<SaveStep>, Invalid> {
    steps.iter().map(|&step| save_step(step)).collect()
}

/// A step of a save, as the wire numbers it.
fn save_step(number: i32) -> Result<SaveStep, Invalid> {
    known(number, "a save's step", |number| {
        Some(match pb::SaveStep::try_from(number).ok()? {
            pb::SaveStep::Environment => SaveStep::Environment,
            pb::SaveStep::Container => SaveStep::Container,
            pb::SaveStep::Install => SaveStep::Install,
            pb::SaveStep::Services => SaveStep::Services,
            pb::SaveStep::Start => SaveStep::Start,
            pb::SaveStep::Branch => SaveStep::Branch,
            pb::SaveStep::Unspecified => return None,
        })
    })
}
