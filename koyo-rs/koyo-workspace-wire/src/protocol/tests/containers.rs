//! A worktree in a container on a server: the files a new one takes along, the bases with an
//! environment, its container as it stands, and **Restart Container** and **Try Again**.

use serde_json::json;

use super::{call, round_trip};
use crate::container::{ContainerFailure, ContainerState, ContainerStep, ProjectPart};
use crate::model::{Bases, Head, Offered, Ref, Worktree, WorktreeId};
use crate::moves::OfferedFile;
use crate::pace::{Count, Pace};
use crate::protocol::Request;

#[test]
fn the_files_a_new_worktree_takes_along_are_offered_in_these_frames() {
    round_trip(
        &call(
            21,
            Request::OfferedFiles {
                project: "/src/app".into(),
            },
        ),
        &json!({"type": "call", "id": 21, "op": "projects.offered", "project": "/src/app"}),
    );
    round_trip(
        &Offered {
            files: vec![OfferedFile {
                path: ".env".into(),
                size: 120,
            }],
        },
        &json!({"files": [{"path": ".env", "size": 120}]}),
    );
}

#[test]
fn the_bases_say_which_have_an_environment() {
    let main = Ref::Local {
        branch: "main".into(),
    };
    let docs = Ref::Remote {
        remote: "origin".into(),
        branch: "docs".into(),
    };
    round_trip(
        &Bases {
            branches: vec![main.clone(), docs],
            default: Some(main.clone()),
            prefix: None,
            environments: vec![main],
        },
        &json!({"branches": [{"kind": "local", "branch": "main"},
            {"kind": "remote", "remote": "origin", "branch": "docs"}],
            "default": {"kind": "local", "branch": "main"}, "prefix": null,
            "environments": [{"kind": "local", "branch": "main"}]}),
    );
}

#[test]
fn a_worktree_s_container_is_listed_as_it_stands() {
    let worktree = |container| Worktree {
        id: WorktreeId("3333".into()),
        path: "/var/lib/koyo/work/app-fix".into(),
        head: Head::Branch("fix".into()),
        main: false,
        moves: 0,
        moving: None,
        container: Some(container),
    };
    let wire = |container| {
        json!({"id": "3333", "path": "/var/lib/koyo/work/app-fix", "head": {"branch": "fix"},
            "main": false, "moves": 0, "moving": null, "container": container})
    };
    let counted = Pace {
        since: 1_781_000_000,
        count: Some(Count { done: 3, of: 12 }),
        takes: Some(240),
        after: Some(95),
    };
    round_trip(
        &worktree(ContainerState::Working {
            step: ContainerStep::Environment,
            pace: counted,
        }),
        &wire(json!({"kind": "working", "step": "environment", "pace": {"since": 1_781_000_000,
            "count": {"done": 3, "of": 12}, "takes": 240, "after": 95}})),
    );
    let first = Pace {
        since: 1_781_000_240,
        count: None,
        takes: None,
        after: None,
    };
    round_trip(
        &worktree(ContainerState::Working {
            step: ContainerStep::Container,
            pace: first,
        }),
        &wire(json!({"kind": "working", "step": "container", "pace": {"since": 1_781_000_240,
            "count": null, "takes": null, "after": null}})),
    );
    round_trip(
        &worktree(ContainerState::Running),
        &wire(json!({"kind": "running"})),
    );
    round_trip(
        &worktree(ContainerState::Failed {
            step: ContainerStep::Environment,
            failure: ContainerFailure::Project {
                part: ProjectPart::Install,
                detail: "install exited with 1".into(),
            },
        }),
        &wire(json!({"kind": "failed", "step": "environment", "failure": {"by": "project",
            "part": "install", "detail": "install exited with 1"}})),
    );
    round_trip(
        &worktree(ContainerState::Failed {
            step: ContainerStep::Container,
            failure: ContainerFailure::Koyo {
                why: "The container stopped before its system said it was up.".into(),
            },
        }),
        &wire(json!({"kind": "failed", "step": "container", "failure": {"by": "koyo",
            "why": "The container stopped before its system said it was up."}})),
    );
    let parts = [
        (ProjectPart::Nix, "nix"),
        (ProjectPart::Install, "install"),
        (ProjectPart::Services, "services"),
        (ProjectPart::Start, "start"),
    ];
    for (part, said) in parts {
        round_trip(&part, &json!(said));
    }
    round_trip(&ContainerStep::Services, &json!("services"));
    round_trip(&ContainerStep::Start, &json!("start"));
}

#[test]
fn a_container_is_restarted_and_its_making_tried_again_in_these_frames() {
    round_trip(
        &call(
            22,
            Request::RestartContainer {
                project: "/data/workspace/repositories/app.git".into(),
                worktree: WorktreeId("3333".into()),
            },
        ),
        &json!({"type": "call", "id": 22, "op": "worktrees.restart",
            "project": "/data/workspace/repositories/app.git", "worktree": "3333"}),
    );
    round_trip(
        &call(
            23,
            Request::TryContainerAgain {
                project: "/data/workspace/repositories/app.git".into(),
                worktree: WorktreeId("3333".into()),
            },
        ),
        &json!({"type": "call", "id": 23, "op": "worktrees.tryAgain",
            "project": "/data/workspace/repositories/app.git", "worktree": "3333"}),
    );
}
