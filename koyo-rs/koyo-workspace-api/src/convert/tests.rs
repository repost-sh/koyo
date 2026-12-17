//! Each value reads back as it was written on the wire: into its message, encoded and decoded as
//! the wire carries it, and out of it again. Those a client or the service also keeps, or hands on
//! as JSON, read back from their JSON too, which is as it says.

use std::fmt::Debug;

use koyo_chat_api::harness::Harness;
use koyo_proto::workspace::v1 as pb;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use super::{refusal, refused};
use crate::failure::{Code, Failure};
use crate::model::{
    Head, Inspected, Key, Listing, Loss, Prefix, Project, Projects, Ref, Removed, Start, Terminal,
    Worktree, WorktreeId,
};
use crate::moves::{MoveState, Moving, Reason};

mod checkout;
mod cloud;
mod containers;
mod environment;
mod hosts;

/// A device's key, as JSON writes it.
const DEVICE: &str = "00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff";

/// `value`, written into its message `P` and read back from the bytes the wire carries, is as it
/// was.
fn on_the_wire<T, P>(value: &T)
where
    T: Clone + PartialEq + Debug + Into<P> + TryFrom<P>,
    <T as TryFrom<P>>::Error: Debug,
    P: prost::Message + Default,
{
    let message: P = value.clone().into();
    let carried = P::decode(message.encode_to_vec().as_slice()).unwrap();
    assert_eq!(&T::try_from(carried).unwrap(), value);
}

/// `value`'s JSON is `json`, and reads back as `value`.
fn as_json<T>(value: &T, json: &Value)
where
    T: Serialize + DeserializeOwned + PartialEq + Debug,
{
    assert_eq!(&serde_json::to_value(value).unwrap(), json, "{value:?}");
    assert_eq!(&serde_json::from_value::<T>(json.clone()).unwrap(), value);
}

/// `failure`, refused with as the service refuses, is read back as it was.
fn refused_as(failure: &Failure) {
    assert_eq!(&refused(&refusal(failure)), failure);
}

#[test]
fn branches_and_starts_name_their_kind() {
    for prefix in [
        Prefix::GithubUser,
        Prefix::Custom {
            prefix: "team".into(),
        },
        Prefix::None,
    ] {
        on_the_wire::<_, pb::Prefix>(&prefix);
    }
    let origin_main = Ref::Remote {
        remote: "origin".into(),
        branch: "main".into(),
    };
    let new = Start::NewBranch {
        base: origin_main,
        prefix: Some("me".into()),
    };
    on_the_wire::<_, pb::Start>(&new);
    as_json(
        &new,
        &json!({"kind": "newBranch", "base": {"kind": "remote", "remote": "origin",
            "branch": "main"}, "prefix": "me"}),
    );
    let existing = Start::Existing {
        branch: Ref::Local {
            branch: "feature".into(),
        },
    };
    on_the_wire::<_, pb::Start>(&existing);
    as_json(
        &existing,
        &json!({"kind": "existing", "branch": {"kind": "local", "branch": "feature"}}),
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
    on_the_wire::<_, pb::Loss>(&loss);
    let terminal = |name: &str, chat| Terminal {
        name: name.into(),
        status: koyo_term_api::Status::Running,
        reason: "command running".into(),
        chat,
    };
    on_the_wire::<_, pb::InspectWorktreeResponse>(&Inspected {
        loss,
        terminals: vec![
            terminal("server", None),
            terminal("opencode", Some(Harness::Opencode)),
        ],
    });
    let unknown = pb::Terminal {
        chat: Some("another".into()),
        ..terminal("chat", None).into()
    };
    let read = Terminal::try_from(unknown).map_err(|invalid| invalid.to_string());
    assert_eq!(read, Err("another isn't a harness Koyo runs".to_owned()));
    on_the_wire::<_, pb::RemoveWorktreeResponse>(&Removed {
        branch_kept: Some("me/fix has new commits, so it was kept.".into()),
    });
    refused_as(&Failure::new(Code::Refused, "Look again."));
    let base = Ref::Remote {
        remote: "origin".into(),
        branch: "main".into(),
    };
    let no_environment = Failure::no_environment(base);
    assert_eq!(
        no_environment.message,
        "origin/main has no .koyo/ environment. An agent can set one up."
    );
    refused_as(&no_environment);
}

#[test]
fn the_host_s_projects_and_a_project_s_worktrees_read_back_as_written() {
    let projects = Projects {
        projects: vec![
            Project {
                path: "/src/app".into(),
                key: Key::Remote {
                    remote: "github.com/owner/app".into(),
                },
                name: "app".into(),
            },
            Project {
                path: "/src/notes.git".into(),
                key: Key::Minted { id: "1111".into() },
                name: "notes".into(),
            },
        ],
    };
    on_the_wire::<_, pb::ListProjectsResponse>(&projects);
    on_the_wire::<_, pb::FollowProjectsResponse>(&projects);
    refused_as(&Failure::new(Code::NotFound, "No project at /x."));
    refused_as(&Failure::new(Code::Invalid, "The call is malformed."));
    let worktrees = vec![
        Worktree {
            id: WorktreeId("1111".into()),
            path: "/src/app".into(),
            head: Head::Branch("main".into()),
            main: true,
            moves: 0,
            moving: None,
            container: None,
        },
        Worktree {
            id: WorktreeId("2222".into()),
            path: "/work/app/a".into(),
            head: Head::Detached("2222".into()),
            main: false,
            moves: 3,
            moving: Some(Moving {
                to: DEVICE.parse().unwrap(),
                state: MoveState::Failed {
                    reason: Reason::BranchAhead,
                },
            }),
            container: None,
        },
    ];
    let listing = Listing {
        worktrees,
        user: Some("me".into()),
    };
    on_the_wire::<_, pb::ListWorktreesResponse>(&listing);
    on_the_wire::<_, pb::FollowWorktreesResponse>(&listing);
    as_json(
        &listing.worktrees,
        &json!([
            {"id": "1111", "path": "/src/app", "head": {"branch": "main"}, "main": true,
                "moves": 0, "moving": null, "container": null},
            {"id": "2222", "path": "/work/app/a", "head": {"detached": "2222"}, "main": false,
                "moves": 3, "moving": {"to": DEVICE, "state": {"kind": "failed",
                "reason": {"kind": "branchAhead"}}}, "container": null}]),
    );
}
