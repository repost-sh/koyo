//! What the pool's hosts say to each other: a move's, and those of a worktree made or removed on
//! one host for another.

use koyo_agent_wire::protocol::ids::ThreadId;
use koyo_agent_wire::protocol::moves::Chat;
use koyo_gateway_wire::{DeviceId, System};
use koyo_proto::workspace::v1 as pb;
use serde_json::json;

use super::{DEVICE, as_json, on_the_wire, refused_as};
use crate::cloud::{Readiness, Step};
use crate::failure::{Code, Failure};
use crate::model::{
    CreatedIn, Head, Identity, Key, Project, Ref, Sending, Start, Worktree, WorktreeId,
};
use crate::moves::{
    Arriving, Asked, Checked, Coming, Copies, Destination, Going, MoveId, MoveState, Moving,
    OfferedFile, Operation, Reason, Reception, Sent, Settled,
};

#[test]
fn a_move_is_asked_and_started_with_these_values() {
    let to: DeviceId = DEVICE.parse().unwrap();
    on_the_wire::<_, pb::StartMoveResponse>(&MoveId("m1".into()));
    on_the_wire::<_, pb::AskMoveResponse>(&Asked::Movable {
        chats: vec![Chat {
            thread_id: ThreadId("t1".into()),
            at_work: true,
        }],
        terminals: Vec::new(),
        destinations: vec![
            Destination {
                host: to,
                going: Going::Arrives {
                    arrival: Arriving::First {
                        files: vec![OfferedFile {
                            path: ".env".into(),
                            size: 12,
                        }],
                    },
                },
            },
            Destination {
                host: to,
                going: Going::Stopped {
                    reason: Reason::Behind {
                        host: to,
                        needs: "1.9".into(),
                    },
                },
            },
        ],
    });
    on_the_wire::<_, pb::AskMoveResponse>(&Asked::Unmovable {
        reason: Reason::UnderWay {
            operation: Operation::CherryPick,
        },
    });
    let waiting = Moving {
        to,
        state: MoveState::Waiting { chats: 2 },
    };
    on_the_wire::<_, pb::Moving>(&waiting);
    as_json(
        &waiting,
        &json!({"to": DEVICE, "state": {"kind": "waiting", "chats": 2}}),
    );
    let moving = Moving {
        to,
        state: MoveState::Moving { environment: true },
    };
    on_the_wire::<_, pb::Moving>(&moving);
    as_json(
        &moving,
        &json!({"to": DEVICE, "state": {"kind": "moving", "environment": true}}),
    );
}

#[test]
fn a_server_says_what_stops_a_move_into_cloud() {
    let no_environment = Checked::Refused {
        reason: Reason::NoEnvironment,
    };
    on_the_wire::<_, pb::CheckMoveResponse>(&no_environment);
    let not_ready = Reason::NotReady {
        readiness: Readiness::Preparing {
            done: vec![Step::Network],
            step: Some(Step::Base),
        },
    };
    on_the_wire::<_, pb::CheckMoveResponse>(&Checked::Refused {
        reason: not_ready.clone(),
    });
    as_json(
        &not_ready,
        &json!({"kind": "notReady", "readiness": {"kind": "preparing",
            "done": [{"kind": "network"}], "step": {"kind": "base"}}}),
    );
    on_the_wire::<_, pb::Reception>(&Reception::Receiving { environment: true });
}

#[test]
fn a_move_is_carried_out_between_its_hosts_with_these_values() {
    let coming = Coming {
        id: MoveId("m1".into()),
        key: Key::Remote {
            remote: "github.com/owner/app".into(),
        },
        name: "app".into(),
        origin: Some("git@github.com:owner/app.git".into()),
        worktree: WorktreeId("2222".into()),
        called: "fix".into(),
        branch: "me/fix".into(),
        sent: Sent {
            tip: "1111".into(),
            staged: None,
            work: "3333".into(),
        },
        carried: true,
        moves: 2,
        parked: vec![DEVICE.parse().unwrap()],
        environment: true,
        identity: Some(Identity {
            name: "Ada".into(),
            email: "ada@example.com".into(),
        }),
    };
    on_the_wire::<_, pb::ReceiveMoveRequest>(&coming);
    as_json(
        &coming,
        &json!({"move": "m1", "key": {"kind": "remote", "remote": "github.com/owner/app"},
            "name": "app", "origin": "git@github.com:owner/app.git", "worktree": "2222",
            "called": "fix", "branch": "me/fix",
            "sent": {"tip": "1111", "staged": null, "work": "3333"}, "carried": true,
            "moves": 2, "parked": [DEVICE], "environment": true,
            "identity": {"name": "Ada", "email": "ada@example.com"}}),
    );
    on_the_wire::<_, pb::SettleMoveResponse>(&Settled { whole: true });
    on_the_wire::<_, pb::Reception>(&Reception::Refused {
        reason: Reason::BranchOpen,
    });
    on_the_wire::<_, pb::Reception>(&Reception::Failed {
        detail: "The host stopped part way, and the move was undone.".into(),
    });
    on_the_wire::<_, pb::CheckMoveResponse>(&Checked::First { tip: None });
    on_the_wire::<_, pb::CheckMoveResponse>(&Checked::Parked {
        tip: Some("4444".into()),
    });
}

#[test]
fn a_move_s_destination_says_where_it_arrived() {
    on_the_wire::<_, pb::Reception>(&Reception::Arrived {
        folder: "/work/app/fix".into(),
        system: System::Linux,
    });
}

#[test]
fn a_worktree_whose_base_another_host_reads_is_made_with_these_values() {
    let key = Key::Remote {
        remote: "github.com/owner/app".into(),
    };
    let start = Start::NewBranch {
        base: Ref::Remote {
            remote: "origin".into(),
            branch: "main".into(),
        },
        prefix: None,
    };
    on_the_wire::<_, pb::Start>(&start);
    as_json(
        &start,
        &json!({"kind": "newBranch", "base": {"kind": "remote", "remote": "origin",
            "branch": "main"}, "prefix": null}),
    );
    on_the_wire::<_, pb::SendProjectResponse>(&Sending {
        name: "app".into(),
        origin: Some("git@github.com:owner/app.git".into()),
        identity: Some(Identity {
            name: "Ada".into(),
            email: "ada@example.com".into(),
        }),
    });
    let created = CreatedIn {
        project: Project {
            path: "/data/workspace/repositories/app.git".into(),
            key,
            name: "app".into(),
        },
        worktree: Worktree {
            id: WorktreeId("3333".into()),
            path: "/work/app/fix".into(),
            head: Head::Branch("fix".into()),
            main: false,
            moves: 0,
            moving: None,
            container: None,
        },
    };
    on_the_wire::<_, pb::CreateWorktreeFromResponse>(&created);
    on_the_wire::<_, pb::SetUpEnvironmentResponse>(&created);
}

#[test]
fn a_worktree_s_parked_copies_are_listed_and_removed_with_these_values() {
    let device: DeviceId = DEVICE.parse().unwrap();
    on_the_wire::<_, pb::ListWorktreeCopiesResponse>(&Copies {
        parked: vec![device],
        owed: Vec::new(),
    });
    on_the_wire::<_, pb::Key>(&Key::Minted { id: "k1".into() });
    refused_as(&Failure::new(Code::Moving, "fix-login is moving to buildbox."));
}
