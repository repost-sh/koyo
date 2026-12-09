//! The frames between the pool's hosts: a move's, and those of a worktree made or removed on
//! one host for another.

use koyo_agent_wire::protocol::ids::ThreadId;
use koyo_agent_wire::protocol::moves::Chat;
use koyo_gateway_wire::{DeviceId, System};
use serde_json::json;

use super::{DEVICE, call, round_trip};
use crate::cloud::{Readiness, Step};
use crate::model::{
    CreatedIn, Head, Identity, Key, Project, Ref, Sending, Start, Worktree, WorktreeId,
};
use crate::moves::{
    Arriving, Asked, Checked, Coming, Copies, Destination, FetchId, Going, MoveId, MoveState,
    Moving, OfferedFile, Operation, Reason, Reception, Sent,
};
use crate::protocol::{ClientFrame, Code, Failure, Request, ServerFrame};

#[test]
fn a_move_is_asked_and_started_in_these_frames() {
    let to: DeviceId = DEVICE.parse().unwrap();
    round_trip(
        &call(
            14,
            Request::StartMove {
                project: "/src/app".into(),
                worktree: WorktreeId("2222".into()),
                to,
                files: vec![".env".into()],
            },
        ),
        &json!({"type": "call", "id": 14, "op": "moves.start", "project": "/src/app",
            "worktree": "2222", "to": DEVICE, "files": [".env"]}),
    );
    round_trip(
        &Request::AskMove {
            project: "/src/app".into(),
            worktree: WorktreeId("2222".into()),
        },
        &json!({"op": "moves.ask", "project": "/src/app", "worktree": "2222"}),
    );
    round_trip(
        &Asked::Movable {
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
        },
        &json!({"kind": "movable", "chats": [{"threadId": "t1", "atWork": true}],
            "terminals": [], "destinations": [
                {"host": DEVICE, "going": {"kind": "arrives",
                    "arrival": {"kind": "first", "files": [{"path": ".env", "size": 12}]}}},
                {"host": DEVICE, "going": {"kind": "stopped",
                    "reason": {"kind": "behind", "host": DEVICE, "needs": "1.9"}}}]}),
    );
    round_trip(
        &Asked::Unmovable {
            reason: Reason::UnderWay {
                operation: Operation::CherryPick,
            },
        },
        &json!({"kind": "unmovable", "reason": {"kind": "underWay", "operation": "cherryPick"}}),
    );
    round_trip(
        &Moving {
            to,
            state: MoveState::Waiting { chats: 2 },
        },
        &json!({"to": DEVICE, "state": {"kind": "waiting", "chats": 2}}),
    );
    round_trip(
        &Moving {
            to,
            state: MoveState::Moving { environment: true },
        },
        &json!({"to": DEVICE, "state": {"kind": "moving", "environment": true}}),
    );
}

#[test]
fn a_server_says_what_stops_a_move_into_cloud_in_these_frames() {
    round_trip(
        &call(
            21,
            Request::CheckMove {
                key: Key::Minted { id: "k1".into() },
                worktree: WorktreeId("2222".into()),
                branch: "fix-login".into(),
                environment: true,
            },
        ),
        &json!({"type": "call", "id": 21, "op": "moves.check", "key": {"kind": "minted",
            "id": "k1"}, "worktree": "2222", "branch": "fix-login", "environment": true}),
    );
    round_trip(
        &Checked::Refused {
            reason: Reason::NoEnvironment,
        },
        &json!({"kind": "refused", "reason": {"kind": "noEnvironment"}}),
    );
    round_trip(
        &Checked::Refused {
            reason: Reason::NotReady {
                readiness: Readiness::Preparing {
                    done: vec![Step::Network],
                    step: Some(Step::Base),
                },
            },
        },
        &json!({"kind": "refused", "reason": {"kind": "notReady", "readiness": {
            "kind": "preparing", "done": [{"kind": "network"}], "step": {"kind": "base"}}}}),
    );
    round_trip(
        &Reception::Receiving { environment: true },
        &json!({"kind": "receiving", "environment": true}),
    );
}

#[test]
fn a_move_is_carried_out_between_its_hosts_in_these_frames() {
    let fix = WorktreeId("2222".into());
    let coming = Coming {
        id: MoveId("m1".into()),
        key: Key::Remote {
            remote: "github.com/owner/app".into(),
        },
        name: "app".into(),
        origin: Some("git@github.com:owner/app.git".into()),
        worktree: fix.clone(),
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
    round_trip(
        &call(
            15,
            Request::ReceiveMove {
                coming: Box::new(coming),
            },
        ),
        &json!({"type": "call", "id": 15, "op": "moves.receive", "coming": {"move": "m1",
            "key": {"kind": "remote", "remote": "github.com/owner/app"}, "name": "app",
            "origin": "git@github.com:owner/app.git", "worktree": "2222", "called": "fix",
            "branch": "me/fix", "sent": {"tip": "1111", "staged": null, "work": "3333"},
            "carried": true, "moves": 2, "parked": [DEVICE], "environment": true,
            "identity": {"name": "Ada", "email": "ada@example.com"}}}),
    );
    round_trip(
        &call(
            16,
            Request::SettleMove {
                id: MoveId("m1".into()),
                worktree: fix,
                moves: 2,
            },
        ),
        &json!({"type": "call", "id": 16, "op": "moves.settle", "move": "m1", "worktree": "2222",
            "moves": 2}),
    );
    round_trip(
        &ClientFrame::Join {
            fetch: FetchId("m1".into()),
            protocol: Some("version=2".into()),
        },
        &json!({"type": "join", "fetch": "m1", "protocol": "version=2"}),
    );
    round_trip(
        &ServerFrame::Fetching {
            protocol: Some("version=2".into()),
        },
        &json!({"type": "fetching", "protocol": "version=2"}),
    );
    round_trip(
        &Reception::Refused {
            reason: Reason::BranchOpen,
        },
        &json!({"kind": "refused", "reason": {"kind": "branchOpen"}}),
    );
    round_trip(
        &Request::ReceptionOf {
            id: MoveId("m1".into()),
        },
        &json!({"op": "moves.reception", "move": "m1"}),
    );
    round_trip(
        &Checked::First { tip: None },
        &json!({"kind": "first", "tip": null}),
    );
}

#[test]
fn a_move_s_destination_says_where_it_arrived_in_these_frames() {
    round_trip(
        &Reception::Arrived {
            folder: "/work/app/fix".into(),
            system: System::Linux,
        },
        &json!({"kind": "arrived", "folder": "/work/app/fix", "system": "Linux"}),
    );
    round_trip(
        &ClientFrame::Pack {
            fetch: FetchId("m1".into()),
        },
        &json!({"type": "pack", "fetch": "m1"}),
    );
}

#[test]
fn a_worktree_whose_base_another_host_reads_is_made_in_these_frames() {
    let key = Key::Remote {
        remote: "github.com/owner/app".into(),
    };
    let from: DeviceId = DEVICE.parse().unwrap();
    let start = Start::NewBranch {
        base: Ref::Remote {
            remote: "origin".into(),
            branch: "main".into(),
        },
        prefix: None,
    };
    round_trip(
        &call(
            17,
            Request::CreateWorktreeFrom {
                key: key.clone(),
                name: "fix".into(),
                start,
                from,
                files: vec![".env".into()],
            },
        ),
        &json!({"type": "call", "id": 17, "op": "worktrees.createFrom",
            "key": {"kind": "remote", "remote": "github.com/owner/app"}, "name": "fix",
            "start": {"kind": "newBranch", "base": {"kind": "remote", "remote": "origin",
                "branch": "main"}, "prefix": null}, "from": DEVICE, "files": [".env"]}),
    );
    round_trip(
        &call(
            18,
            Request::SendProject {
                key: key.clone(),
                to: from,
                fetch: FetchId("f1".into()),
                files: vec![".env".into(), "web/.env.local".into()],
            },
        ),
        &json!({"type": "call", "id": 18, "op": "projects.send",
            "key": {"kind": "remote", "remote": "github.com/owner/app"}, "to": DEVICE,
            "fetch": "f1", "files": [".env", "web/.env.local"]}),
    );
    round_trip(
        &Sending {
            name: "app".into(),
            origin: Some("git@github.com:owner/app.git".into()),
            identity: Some(Identity {
                name: "Ada".into(),
                email: "ada@example.com".into(),
            }),
        },
        &json!({"name": "app", "origin": "git@github.com:owner/app.git",
            "identity": {"name": "Ada", "email": "ada@example.com"}}),
    );
    round_trip(
        &CreatedIn {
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
        },
        &json!({"project": {"path": "/data/workspace/repositories/app.git",
            "key": {"kind": "remote", "remote": "github.com/owner/app"}, "name": "app"},
            "worktree": {"id": "3333", "path": "/work/app/fix", "head": {"branch": "fix"},
                "main": false, "moves": 0, "moving": null, "container": null}}),
    );
}

#[test]
fn a_worktree_s_parked_copies_are_listed_and_removed_in_these_frames() {
    let key = Key::Minted { id: "k1".into() };
    let device: DeviceId = DEVICE.parse().unwrap();
    round_trip(
        &call(
            19,
            Request::WorktreeCopies {
                project: "/src/app".into(),
                worktree: WorktreeId("2222".into()),
            },
        ),
        &json!({"type": "call", "id": 19, "op": "worktrees.copies", "project": "/src/app",
            "worktree": "2222"}),
    );
    round_trip(
        &Copies {
            parked: vec![device],
            owed: Vec::new(),
        },
        &json!({"parked": [DEVICE], "owed": []}),
    );
    round_trip(
        &call(
            20,
            Request::RemoveParked {
                key,
                worktree: WorktreeId("2222".into()),
                delete_branch: true,
            },
        ),
        &json!({"type": "call", "id": 20, "op": "moves.removeParked",
            "key": {"kind": "minted", "id": "k1"}, "worktree": "2222", "deleteBranch": true}),
    );
    round_trip(
        &Failure::new(Code::Moving, "fix-login is moving to buildbox."),
        &json!({"code": "moving", "message": "fix-login is moving to buildbox."}),
    );
}
