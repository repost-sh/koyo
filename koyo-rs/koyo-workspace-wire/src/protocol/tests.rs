use koyo_frame::{Behind, Side};
use serde_json::json;

use super::*;
use crate::model::{Head, Inspected, Loss, Project, Ref, Removed, Terminal, Worktree};

fn round_trip<T>(frame: &T, wire: &Value)
where
    T: Serialize + serde::de::DeserializeOwned + PartialEq + fmt::Debug,
{
    assert_eq!(&serde_json::to_value(frame).unwrap(), wire, "{frame:?}");
    assert_eq!(&serde_json::from_value::<T>(wire.clone()).unwrap(), frame);
}

fn call(id: u64, request: Request) -> ClientFrame {
    ClientFrame::Call { id, request }
}

#[test]
fn client_frames_read_back_as_written() {
    round_trip(
        &ClientFrame::Hello(Hello::new("1.9.0")),
        &json!({"type": "hello", "protocol": PROTOCOL, "release": "1.9.0"}),
    );
    round_trip(
        &call(1, Request::ListProjects),
        &json!({"type": "call", "id": 1, "op": "projects.list"}),
    );
    round_trip(
        &call(13, Request::FollowProjects),
        &json!({"type": "call", "id": 13, "op": "projects.follow"}),
    );
    round_trip(
        &call(
            2,
            Request::AddProject {
                path: "/src/app".into(),
            },
        ),
        &json!({"type": "call", "id": 2, "op": "projects.add", "path": "/src/app"}),
    );
    round_trip(
        &call(
            3,
            Request::RemoveProject {
                project: "/src/app".into(),
            },
        ),
        &json!({"type": "call", "id": 3, "op": "projects.remove", "project": "/src/app"}),
    );
    round_trip(
        &call(
            4,
            Request::ListWorktrees {
                project: "/src/app".into(),
            },
        ),
        &json!({"type": "call", "id": 4, "op": "worktrees.list", "project": "/src/app"}),
    );
    round_trip(
        &call(
            5,
            Request::FollowWorktrees {
                project: "/src/app".into(),
            },
        ),
        &json!({"type": "call", "id": 5, "op": "worktrees.follow", "project": "/src/app"}),
    );
    round_trip(
        &call(9, Request::HostFacts),
        &json!({"type": "call", "id": 9, "op": "host.facts"}),
    );
    round_trip(
        &call(10, Request::SetWorktreesDir { dir: None }),
        &json!({"type": "call", "id": 10, "op": "host.setWorktreesDir", "dir": null}),
    );
}

#[test]
fn branches_and_starts_name_their_kind() {
    for (prefix, wire) in [
        (Prefix::GithubUser, json!({"kind": "githubUser"})),
        (
            Prefix::Custom {
                prefix: "team".into(),
            },
            json!({"kind": "custom", "prefix": "team"}),
        ),
        (Prefix::None, json!({"kind": "none"})),
    ] {
        round_trip(
            &call(
                6,
                Request::ListBranches {
                    project: "/src/app".into(),
                    prefix,
                },
            ),
            &json!({"type": "call", "id": 6, "op": "branches.list", "project": "/src/app",
                "prefix": wire}),
        );
    }
    let origin_main = Ref::Remote {
        remote: "origin".into(),
        branch: "main".into(),
    };
    round_trip(
        &call(
            7,
            Request::CreateWorktree {
                project: "/src/app".into(),
                name: "Fix Retries".into(),
                start: Start::NewBranch {
                    base: origin_main,
                    prefix: Some("me".into()),
                },
            },
        ),
        &json!({"type": "call", "id": 7, "op": "worktrees.create", "project": "/src/app",
            "name": "Fix Retries", "start": {"kind": "newBranch",
            "base": {"kind": "remote", "remote": "origin", "branch": "main"}, "prefix": "me"}}),
    );
    round_trip(
        &call(
            8,
            Request::CreateWorktree {
                project: "/src/app".into(),
                name: String::new(),
                start: Start::Existing {
                    branch: Ref::Local {
                        branch: "feature".into(),
                    },
                },
            },
        ),
        &json!({"type": "call", "id": 8, "op": "worktrees.create", "project": "/src/app",
            "name": "", "start": {"kind": "existing",
            "branch": {"kind": "local", "branch": "feature"}}}),
    );
}

#[test]
fn removing_a_worktree_says_what_was_shown_and_what_goes() {
    let loss = Loss {
        head: Head::Branch("me/fix".into()),
        tip: "1111".into(),
        changes: vec!["src/lib.rs".into()],
        ignored: vec!["target/".into()],
        unmerged: 2,
        made_here: true,
    };
    let loss_wire = json!({"head": {"branch": "me/fix"}, "tip": "1111",
        "changes": ["src/lib.rs"], "ignored": ["target/"], "unmerged": 2, "madeHere": true});
    round_trip(
        &call(
            11,
            Request::InspectWorktree {
                project: "/src/app".into(),
                path: "/work/app/fix".into(),
            },
        ),
        &json!({"type": "call", "id": 11, "op": "worktrees.inspect", "project": "/src/app",
            "path": "/work/app/fix"}),
    );
    round_trip(
        &call(
            12,
            Request::RemoveWorktree {
                project: "/src/app".into(),
                path: "/work/app/fix".into(),
                loss: loss.clone(),
                delete_branch: true,
            },
        ),
        &json!({"type": "call", "id": 12, "op": "worktrees.remove", "project": "/src/app",
            "path": "/work/app/fix", "loss": loss_wire, "deleteBranch": true}),
    );
    round_trip(
        &Inspected {
            loss,
            terminals: vec![Terminal {
                name: "server".into(),
                status: koyo_term_wire::Status::Running,
                reason: "command running".into(),
                chat: None,
            }],
        },
        &json!({"loss": loss_wire, "terminals": [{"name": "server", "status": "running",
            "reason": "command running", "chat": null}]}),
    );
    round_trip(
        &Removed {
            branch_kept: Some("me/fix has new commits, so it was kept.".into()),
        },
        &json!({"branchKept": "me/fix has new commits, so it was kept."}),
    );
    round_trip(
        &ServerFrame::answer(12, Err(Failure::new(Code::Refused, "Look again."))),
        &json!({"type": "error", "id": 12,
            "error": {"code": "refused", "message": "Look again."}}),
    );
}

#[test]
fn server_frames_read_back_as_written() {
    round_trip(
        &ServerFrame::Welcome(Welcome {
            protocol: PROTOCOL,
            release: "1.9.0".into(),
            daemon: DAEMON_VERSION,
        }),
        &json!({"type": "welcome", "protocol": PROTOCOL, "release": "1.9.0",
            "daemon": DAEMON_VERSION}),
    );
    round_trip(
        &ServerFrame::Behind {
            protocol: 2,
            release: "2.0.0".into(),
            behind: Behind {
                side: Side::Client,
                needs: "2.0.0".into(),
            },
        },
        &json!({"type": "behind", "protocol": 2, "release": "2.0.0", "side": "client",
            "needs": "2.0.0"}),
    );
    round_trip(
        &ServerFrame::answer(4, Ok(json!({"user": null}))),
        &json!({"type": "result", "id": 4, "output": {"user": null}}),
    );
    round_trip(
        &ServerFrame::answer(5, Err(Failure::new(Code::NotFound, "No project at /x."))),
        &json!({"type": "error", "id": 5,
            "error": {"code": "notFound", "message": "No project at /x."}}),
    );
    round_trip(
        &ServerFrame::Error {
            id: None,
            error: Failure::new(Code::Invalid, "The frame is malformed."),
        },
        &json!({"type": "error", "error": {"code": "invalid",
            "message": "The frame is malformed."}}),
    );
    round_trip(
        &ServerFrame::Projects(Projects {
            projects: vec![Project {
                path: "/src/app".into(),
                name: "app".into(),
            }],
        }),
        &json!({"type": "projects", "projects": [{"path": "/src/app", "name": "app"}]}),
    );
    round_trip(
        &ServerFrame::Worktrees(Followed {
            project: "/src/app".into(),
            worktrees: vec![
                Worktree {
                    path: "/src/app".into(),
                    head: Head::Branch("main".into()),
                    main: true,
                },
                Worktree {
                    path: "/work/app/a".into(),
                    head: Head::Detached("2222".into()),
                    main: false,
                },
            ],
            user: Some("me".into()),
        }),
        &json!({"type": "worktrees", "project": "/src/app", "worktrees": [
            {"path": "/src/app", "head": {"branch": "main"}, "main": true},
            {"path": "/work/app/a", "head": {"detached": "2222"}, "main": false}],
            "user": "me"}),
    );
}
