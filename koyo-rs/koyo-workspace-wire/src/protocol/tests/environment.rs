//! Setting up a project's environment (`docs/cloud.md` 4.2): the setup's worktree, the
//! Environment panel's follow of its `.koyo/` and its save, and the branch it's saved on, taken
//! by this Mac.

use std::collections::BTreeMap;

use koyo_gateway_wire::DeviceId;
use serde_json::json;

use super::{DEVICE, call, round_trip};
use crate::container::ProjectPart;
use crate::environment::{
    ComposeService, Dependency, Environment, FollowedEnvironment, KoyoYml, Nix, Package, Part,
    Save, SaveFailure, SaveStep, Written,
};
use crate::model::{Identity, Key, Ref, Signature, WorktreeId};
use crate::pace::Pace;
use crate::protocol::{Request, ServerFrame};

fn monorepo() -> Key {
    Key::Remote {
        remote: "github.com/team/monorepo".into(),
    }
}

#[test]
fn an_environment_is_set_up_saved_and_its_branch_taken_in_these_frames() {
    let device: DeviceId = DEVICE.parse().unwrap();
    let key = json!({"kind": "remote", "remote": "github.com/team/monorepo"});
    round_trip(
        &call(
            24,
            Request::SetUpEnvironment {
                key: monorepo(),
                base: Ref::Local {
                    branch: "main".into(),
                },
                from: device,
                files: vec![".env".into()],
            },
        ),
        &json!({"type": "call", "id": 24, "op": "worktrees.setUp", "key": key,
            "base": {"kind": "local", "branch": "main"}, "from": DEVICE, "files": [".env"]}),
    );
    let project = "/data/workspace/repositories/monorepo.git";
    round_trip(
        &call(
            25,
            Request::FollowEnvironment {
                project: project.into(),
                worktree: WorktreeId("4444".into()),
            },
        ),
        &json!({"type": "call", "id": 25, "op": "environment.follow", "project": project,
            "worktree": "4444"}),
    );
    round_trip(
        &call(
            26,
            Request::SaveEnvironment {
                project: project.into(),
                worktree: WorktreeId("4444".into()),
                to: device,
                by: Signature {
                    author: Identity {
                        name: "Ada".into(),
                        email: "ada@example.com".into(),
                    },
                    committer: Identity {
                        name: "Ada".into(),
                        email: "ada@work.example".into(),
                    },
                },
            },
        ),
        &json!({"type": "call", "id": 26, "op": "environment.save", "project": project,
            "worktree": "4444", "to": DEVICE,
            "by": {"author": {"name": "Ada", "email": "ada@example.com"},
                "committer": {"name": "Ada", "email": "ada@work.example"}}}),
    );
    round_trip(
        &call(
            27,
            Request::TakeBranch {
                key: monorepo(),
                from: device,
                branch: "koyo/environment".into(),
            },
        ),
        &json!({"type": "call", "id": 27, "op": "branches.take", "key": key, "from": DEVICE,
            "branch": "koyo/environment"}),
    );
}

#[test]
fn an_environment_is_followed_as_it_is_written_and_saved() {
    round_trip(
        &Environment {
            written: Written::default(),
            save: Save::Unsaved,
        },
        &json!({"written": {"tree": null,
            "nix": {"nixpkgs": "unwritten", "packages": "unwritten"},
            "dependencies": "unwritten", "services": "unwritten", "yml": "unwritten"},
            "save": {"kind": "unsaved"}}),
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
    round_trip(
        &ServerFrame::Environment(Box::new(FollowedEnvironment {
            project: "/data/workspace/repositories/monorepo.git".into(),
            worktree: WorktreeId("4444".into()),
            environment: Environment {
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
            },
        })),
        &json!({"type": "environment", "project": "/data/workspace/repositories/monorepo.git",
            "worktree": "4444", "environment": {
                "written": {"tree": "4b825dc642cb6eb9a060e54bf8d69288fbee4904",
                    "nix": {"nixpkgs": {"read": "nixos-26.11"},
                        "packages": {"read": [{"name": "nodejs", "version": "22.11.0"},
                            {"name": "pnpm", "version": null}]}},
                    "dependencies": {"read": [{"manager": "pnpm",
                        "lockfile": "pnpm-lock.yaml"}]},
                    "services": {"read": [{"name": "db", "image": "postgres:16",
                        "ports": ["5432"]}]},
                    "yml": {"read": {"install": "pnpm install", "start": null,
                        "processes": {"web": "pnpm dev"}}}},
                "save": {"kind": "saving", "done": ["environment", "container"],
                    "step": "install", "pace": {"since": 1_781_000_000, "count": null,
                        "takes": 60, "after": 30}}}}),
    );
    let unread: Part<Vec<String>> = Part::Unread {
        why: "nix eval exited with 1".into(),
    };
    round_trip(&unread, &json!({"unread": {"why": "nix eval exited with 1"}}));
    round_trip(&Part::<Vec<String>>::Reading, &json!("reading"));
}

#[test]
fn a_save_is_saved_or_failed_in_the_project_s_work_or_koyo_s_in_these_frames() {
    round_trip(&Save::Saved, &json!({"kind": "saved"}));
    round_trip(
        &Save::Failed {
            done: vec![SaveStep::Container, SaveStep::Install],
            step: SaveStep::Start,
            failure: SaveFailure::Project {
                part: ProjectPart::Start,
                detail: "start exited with 1".into(),
                output: "pg_ctl: could not start server\n".into(),
            },
        },
        &json!({"kind": "failed", "done": ["container", "install"], "step": "start",
            "failure": {"by": "project", "part": "start", "detail": "start exited with 1",
                "output": "pg_ctl: could not start server\n"}}),
    );
    round_trip(
        &Save::Failed {
            done: Vec::new(),
            step: SaveStep::Branch,
            failure: SaveFailure::Koyo {
                why: "cannot lock ref 'refs/heads/koyo/environment'".into(),
            },
        },
        &json!({"kind": "failed", "done": [], "step": "branch",
            "failure": {"by": "koyo", "why": "cannot lock ref 'refs/heads/koyo/environment'"}}),
    );
    let steps = [
        (SaveStep::Environment, "environment"),
        (SaveStep::Container, "container"),
        (SaveStep::Install, "install"),
        (SaveStep::Services, "services"),
        (SaveStep::Start, "start"),
        (SaveStep::Branch, "branch"),
    ];
    for (step, wire) in steps {
        round_trip(&step, &json!(wire));
    }
}
