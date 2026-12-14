//! A worktree in a container on a server: the files a new one takes along, the bases with an
//! environment, and its container as it stands.

use koyo_proto::workspace::v1 as pb;
use serde_json::json;

use super::{as_json, on_the_wire};
use crate::container::{ContainerFailure, ContainerState, ContainerStep, ProjectPart};
use crate::model::{Bases, Head, Offered, Ref, Worktree, WorktreeId};
use crate::moves::OfferedFile;
use crate::pace::{Count, Pace};

#[test]
fn the_files_a_new_worktree_takes_along_are_offered_as_written() {
    on_the_wire::<_, pb::ListOfferedFilesResponse>(&Offered {
        files: vec![OfferedFile {
            path: ".env".into(),
            size: 120,
        }],
    });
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
    on_the_wire::<_, pb::ListBranchesResponse>(&Bases {
        branches: vec![main.clone(), docs],
        default: Some(main.clone()),
        prefix: None,
        environments: vec![main],
        folder: "/Users/me/koyo/workspaces/koyo".into(),
    });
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
    let listed = |container, json| {
        let worktree = worktree(container);
        on_the_wire::<_, pb::Worktree>(&worktree);
        as_json(&worktree, &wire(json));
    };
    let counted = Pace {
        since: 1_781_000_000,
        count: Some(Count { done: 3, of: 12 }),
        takes: Some(240),
        after: Some(95),
    };
    listed(
        ContainerState::Working {
            step: ContainerStep::Environment,
            pace: counted,
        },
        json!({"kind": "working", "step": "environment", "pace": {"since": 1_781_000_000,
            "count": {"done": 3, "of": 12}, "takes": 240, "after": 95}}),
    );
    let first = Pace {
        since: 1_781_000_240,
        count: None,
        takes: None,
        after: None,
    };
    listed(
        ContainerState::Working {
            step: ContainerStep::Container,
            pace: first,
        },
        json!({"kind": "working", "step": "container", "pace": {"since": 1_781_000_240,
            "count": null, "takes": null, "after": null}}),
    );
    listed(ContainerState::Running, json!({"kind": "running"}));
    listed(
        ContainerState::Failed {
            step: ContainerStep::Environment,
            failure: ContainerFailure::Project {
                part: ProjectPart::Install,
                detail: "install exited with 1".into(),
            },
        },
        json!({"kind": "failed", "step": "environment", "failure": {"by": "project",
            "part": "install", "detail": "install exited with 1"}}),
    );
    listed(
        ContainerState::Failed {
            step: ContainerStep::Container,
            failure: ContainerFailure::Koyo {
                why: "The container stopped before its system said it was up.".into(),
            },
        },
        json!({"kind": "failed", "step": "container", "failure": {"by": "koyo",
            "why": "The container stopped before its system said it was up."}}),
    );
    let parts = [
        (ProjectPart::Nix, "nix"),
        (ProjectPart::Install, "install"),
        (ProjectPart::Services, "services"),
        (ProjectPart::Start, "start"),
    ];
    for (part, said) in parts {
        let failure = ContainerFailure::Project {
            part,
            detail: String::new(),
        };
        on_the_wire::<_, pb::ContainerFailure>(&failure);
        as_json(&part, &json!(said));
    }
    for (step, said) in [
        (ContainerStep::Services, "services"),
        (ContainerStep::Start, "start"),
    ] {
        let failed = ContainerState::Failed {
            step,
            failure: ContainerFailure::Koyo { why: String::new() },
        };
        on_the_wire::<_, pb::ContainerState>(&failed);
        as_json(&step, &json!(said));
    }
}
