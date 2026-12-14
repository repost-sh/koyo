//! Setting up a project's environment: the setup's worktree, the Environment panel's follow of
//! its `.koyo/` and its save, and the branch it's saved on, taken by this Mac.

use std::collections::BTreeMap;

use koyo_proto::workspace::v1 as pb;
use serde_json::json;

use super::{as_json, on_the_wire};
use crate::container::ProjectPart;
use crate::environment::{
    ComposeService, Dependency, Environment, KoyoYml, Nix, Package, Part, Save, SaveFailure,
    SaveStep, Written,
};
use crate::model::{Identity, Key, Ref, Signature};
use crate::pace::Pace;

#[test]
fn an_environment_is_set_up_saved_and_its_branch_taken_with_these_values() {
    let key = Key::Remote {
        remote: "github.com/team/monorepo".into(),
    };
    on_the_wire::<_, pb::Key>(&key);
    as_json(
        &key,
        &json!({"kind": "remote", "remote": "github.com/team/monorepo"}),
    );
    let base = Ref::Local {
        branch: "main".into(),
    };
    on_the_wire::<_, pb::Ref>(&base);
    as_json(&base, &json!({"kind": "local", "branch": "main"}));
    on_the_wire::<_, pb::Signature>(&Signature {
        author: Identity {
            name: "Ada".into(),
            email: "ada@example.com".into(),
        },
        committer: Identity {
            name: "Ada".into(),
            email: "ada@work.example".into(),
        },
    });
}

#[test]
fn an_environment_is_followed_as_it_is_written_and_saved() {
    let unsaved = Environment {
        written: Written::default(),
        save: Save::Unsaved,
    };
    on_the_wire::<_, pb::FollowEnvironmentResponse>(&unsaved);
    as_json(
        &unsaved.written,
        &json!({"tree": null, "nix": {"nixpkgs": "unwritten", "packages": "unwritten"},
            "dependencies": "unwritten", "services": "unwritten", "yml": "unwritten"}),
    );
    let written = Written {
        tree: Some("4b825dc642cb6eb9a060e54bf8d69288fbee4904".into()),
        nix: Nix {
            nixpkgs: Part::Read("nixos-26.11".into()),
            packages: Part::Read(vec![
                Package {
                    name: "nodejs".into(),
                    version: Some("22.11.0".into()),
                },
                Package {
                    name: "pnpm".into(),
                    version: None,
                },
            ]),
        },
        dependencies: Part::Read(vec![Dependency {
            manager: "pnpm".into(),
            lockfile: "pnpm-lock.yaml".into(),
        }]),
        services: Part::Read(vec![ComposeService {
            name: "db".into(),
            image: Some("postgres:16".into()),
            ports: vec!["5432".into()],
        }]),
        yml: Part::Read(KoyoYml {
            install: Some("pnpm install".into()),
            start: None,
            processes: BTreeMap::from([("web".into(), "pnpm dev".into())]),
        }),
    };
    as_json(
        &written,
        &json!({"tree": "4b825dc642cb6eb9a060e54bf8d69288fbee4904",
            "nix": {"nixpkgs": {"read": "nixos-26.11"},
                "packages": {"read": [{"name": "nodejs", "version": "22.11.0"},
                    {"name": "pnpm", "version": null}]}},
            "dependencies": {"read": [{"manager": "pnpm", "lockfile": "pnpm-lock.yaml"}]},
            "services": {"read": [{"name": "db", "image": "postgres:16", "ports": ["5432"]}]},
            "yml": {"read": {"install": "pnpm install", "start": null,
                "processes": {"web": "pnpm dev"}}}}),
    );
    on_the_wire::<_, pb::FollowEnvironmentResponse>(&Environment {
        written,
        save: Save::Saving {
            done: vec![SaveStep::Environment, SaveStep::Container],
            step: SaveStep::Install,
            pace: Pace {
                since: 1_781_000_000,
                count: None,
                takes: Some(60),
                after: Some(30),
            },
        },
    });
    let unread: Part<Vec<Package>> = Part::Unread {
        why: "nix eval exited with 1".into(),
    };
    on_the_wire::<_, pb::PackagesPart>(&unread);
    as_json(&unread, &json!({"unread": {"why": "nix eval exited with 1"}}));
    on_the_wire::<_, pb::PackagesPart>(&Part::<Vec<Package>>::Reading);
    as_json(&Part::<Vec<Package>>::Reading, &json!("reading"));
}

#[test]
fn a_save_is_saved_or_failed_in_the_project_s_work_or_koyo_s() {
    on_the_wire::<_, pb::Save>(&Save::Saved);
    on_the_wire::<_, pb::Save>(&Save::Failed {
        done: vec![SaveStep::Container, SaveStep::Install],
        step: SaveStep::Start,
        failure: SaveFailure::Project {
            part: ProjectPart::Start,
            detail: "start exited with 1".into(),
            output: "pg_ctl: could not start server\n".into(),
        },
    });
    on_the_wire::<_, pb::Save>(&Save::Failed {
        done: Vec::new(),
        step: SaveStep::Branch,
        failure: SaveFailure::Koyo {
            why: "cannot lock ref 'refs/heads/koyo/environment'".into(),
        },
    });
    let steps = [
        SaveStep::Environment,
        SaveStep::Container,
        SaveStep::Install,
        SaveStep::Services,
        SaveStep::Start,
        SaveStep::Branch,
    ];
    on_the_wire::<_, pb::Save>(&Save::Failed {
        done: steps.to_vec(),
        step: SaveStep::Branch,
        failure: SaveFailure::Koyo { why: String::new() },
    });
}
