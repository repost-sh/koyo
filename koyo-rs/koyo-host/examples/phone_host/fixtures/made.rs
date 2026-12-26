//! The core's values no live run gives, made here and serialized as the C boundary carries
//! them: one of each request the app sends, with values its tests make again; one of each error
//! a host or the network would have to fail for; and a pool with a device in each state.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use koyo_agent::ids::{RequestId, RunId, ThreadId};
use koyo_agent::methods::{RespondParams, UpdateParams};
use koyo_agent::model::{Effort, Mode};
use koyo_agent::requests::{Decision, PlanDecision, Response};
use koyo_agent::verbosity::Preset;
use koyo_app_api::accounts::AccountPick;
use koyo_app_api::ops::accounts::AccountProvider;
use koyo_app_api::ops::shared::Edge;
use koyo_gateway_control::{Build, DeviceId, System};
use koyo_phone::{
    Act, Checkout, Device, DeviceState, FileToSend, NewWorktree, Next, NextKind, On, PaneAct, PaneWith, PhoneError,
    PullRequest, QueueAct, Request, Service, ServiceState, State, Update,
};
use koyo_pool_api::failure::{ErrorCode, Failure};
use koyo_workspace_control::{
    Head, Key, Loss, Prefix, PullRequestState, Ref, Start, WorktreeId,
};
use koyo_term_control::{Handle, Size};

use super::pictures;
use crate::host::Failed;

/// The host the requests name: 32 bytes of 7.
fn host() -> DeviceId {
    DeviceId::from_bytes([7; 32])
}

/// One of each request, and of each act on a terminal, with the values the app's test makes.
pub fn requests() -> Vec<Request> {
    let host = host();
    let project = PathBuf::from("/Users/me/koyo");
    let thread = ThreadId("thread-1".to_owned());
    let mut requests = vec![
        Request::Join {
            code: "KOYO:100.101.102.103:6278/48219937".to_owned(),
        },
        Request::Remove {
            device: DeviceId::from_bytes([8; 32]),
        },
        Request::Reconnect {},
        Request::Home { host },
        Request::HomeHost { host: Some(host) },
        Request::HomeHost { host: None },
        Request::CreateThread {
            host,
            cwd: "/Users/me/koyo".to_owned(),
        },
        Request::OpenThread {
            host,
            thread: thread.clone(),
        },
        Request::Catalog {
            host,
            cwd: "/Users/me/koyo".to_owned(),
            provider: Some("claude".to_owned()),
        },
        Request::UpdateThread {
            host,
            params: UpdateParams {
                model: Some(Some("claude-opus-5-5".to_owned())),
                effort: Some(None),
                permission: Some(Some(Mode::AcceptEdits)),
                ..UpdateParams::of(thread.clone())
            },
        },
        Request::UpdateThread {
            host,
            params: UpdateParams {
                effort: Some(Some(Effort::Xhigh)),
                ..UpdateParams::of(thread.clone())
            },
        },
        Request::LeaveThread {
            host,
            thread: thread.clone(),
        },
        Request::ReadThread {
            host,
            thread: thread.clone(),
            back: true,
        },
        Request::CloseThread {
            host,
            thread: thread.clone(),
        },
        Request::Send {
            host,
            thread: thread.clone(),
            text: "Look at this".to_owned(),
            files: vec![FileToSend {
                path: PathBuf::from("/tmp/photo.jpg"),
                name: "photo.jpg".to_owned(),
                mime: "image/jpeg".to_owned(),
                on_host: None,
            }],
        },
        Request::Stop {
            host,
            thread: thread.clone(),
        },
    ];
    requests.extend(pictures::requests(host, &thread));
    requests.extend(queue_acts().into_iter().map(|act| Request::Queue {
        host,
        thread: thread.clone(),
        act,
    }));
    requests.push(Request::ChatVerbosity {
        preset: Preset::Quiet,
    });
    requests.extend(responses(&thread));
    requests.push(Request::OpenTerminal {
        host,
        worktree: project.clone(),
    });
    requests.extend(acts());
    requests.extend(worktrees(&project));
    requests.extend(layouts(&thread));
    requests
}

/// One of each act on a chat's queue, on the message the run `run-2` waits to send.
fn queue_acts() -> Vec<QueueAct> {
    let run = RunId("run-2".to_owned());
    vec![
        QueueAct::Resume,
        QueueAct::Clear,
        QueueAct::SendNow { run: run.clone() },
        QueueAct::Remove { run: run.clone() },
        QueueAct::Edit {
            run,
            text: "Look at that".to_owned(),
        },
    ]
}

/// The worktree the requests of a checkout name.
fn worktree() -> WorktreeId {
    WorktreeId("0193b6a2-7c41-7d55-9f30-2a8c4e1d0b77".to_owned())
}

/// What's followed of a checkout with changes, commits to push and a pull request on GitHub.
pub fn checkout() -> Update {
    Update::Checkout {
        host: host(),
        worktree: worktree(),
        checkout: Some(Checkout {
            added: 128,
            removed: 14,
            changes: "3 files".to_owned(),
            next: Some(Next {
                kind: NextKind::Push,
                says: "2 commits to push".to_owned(),
            }),
            pull_request: Some(PullRequest {
                says: "#42 Settle the ledger under one lock".to_owned(),
                stands: "Open".to_owned(),
                state: PullRequestState::Open,
                url: "https://github.com/koyo/koyo/pull/42".to_owned(),
            }),
        }),
    }
}

/// One of each request of a worktree's checkout, and of a Mac's layout, settings and look.
fn layouts(thread: &ThreadId) -> Vec<Request> {
    let host = host();
    let worktree = worktree();
    let split = |with| PaneAct::Split {
        pane: 4,
        edge: Edge::Right,
        with,
    };
    let acts = [
        split(PaneWith::Terminal(Handle("term_1".to_owned()))),
        split(PaneWith::Chat(thread.clone())),
        PaneAct::Close {
            pane: 4,
            discard: true,
        },
        PaneAct::CloseTab {
            pane: 4,
            discard: false,
        },
        PaneAct::Reopen { closed: 12 },
        PaneAct::MoveTab { pane: 4, to: 0 },
        PaneAct::Attach { pane: 4 },
        PaneAct::Detach {
            pane: 4,
            terminal: Handle("term_1".to_owned()),
        },
    ];
    let mut requests = vec![
        Request::Checkout {
            host,
            worktree: worktree.clone(),
        },
        Request::LeaveCheckout { host, worktree },
    ];
    requests.extend(acts.into_iter().map(|act| Request::Pane { host, act }));
    requests.extend([
        Request::Settings { host },
        Request::Look { host },
        Request::Appearance { dark: false },
        Request::Themes {},
        Request::Acknowledgements {},
        Request::PickTheme {
            host,
            theme: "github-dark".to_owned(),
        },
        Request::Accounts { host },
        Request::PickAccount {
            host,
            pick: AccountPick {
                provider: AccountProvider::Claude,
                id: "ana@example.com".to_owned(),
            },
        },
    ]);
    requests
}

/// One of each request of New Worktree and Delete on `project`.
fn worktrees(project: &Path) -> Vec<Request> {
    let host = host();
    let start = Start::NewBranch {
        base: Ref::Local {
            branch: "main".to_owned(),
        },
        prefix: Some("me".to_owned()),
    };
    let new = |on| {
        Request::CreateWorktree(NewWorktree {
            host,
            project: project.to_owned(),
            key: Key::Remote {
                remote: "github.com/me/koyo".to_owned(),
            },
            project_name: "koyo".to_owned(),
            name: "Fix login".to_owned(),
            start: start.clone(),
            on,
        })
    };
    let worktree = WorktreeId("/Users/me/koyo-fix-login".to_owned());
    vec![
        Request::Branches {
            host,
            project: project.to_owned(),
            prefix: Prefix::GithubUser,
        },
        Request::Branches {
            host,
            project: project.to_owned(),
            prefix: Prefix::Custom {
                prefix: "me".to_owned(),
            },
        },
        Request::Servers { host },
        Request::Preview {
            name: "Fix login".to_owned(),
            start: start.clone(),
            folder: Some(PathBuf::from("/Users/me/koyo/workspaces/koyo")),
        },
        Request::Preview {
            name: "Fix login".to_owned(),
            start: Start::Existing {
                branch: Ref::Remote {
                    remote: "origin".to_owned(),
                    branch: "fix-login".to_owned(),
                },
            },
            folder: Some(PathBuf::from("/Users/me/koyo/workspaces/koyo")),
        },
        Request::OfferedFiles {
            host,
            project: project.to_owned(),
        },
        new(On::Host),
        new(On::Cloud {
            server: DeviceId::from_bytes([9; 32]),
            files: vec![".env".to_owned()],
        }),
        Request::InspectWorktree {
            host,
            project: project.to_owned(),
            worktree: worktree.clone(),
        },
        Request::DeleteWorktree {
            host,
            project: project.to_owned(),
            worktree,
            loss: Loss {
                head: Head::Branch("me/fix-login".to_owned()),
                tip: "0123abcd".to_owned(),
                changes: vec!["notes.txt".to_owned()],
                ignored: Vec::new(),
                unmerged: 0,
                made_here: true,
            },
            delete_branch: true,
        },
    ]
}

/// One of each kind of answer to what an agent asks in `thread`.
fn responses(thread: &ThreadId) -> Vec<Request> {
    let responses = [
        Response::Approval {
            decision: Decision::AllowSession,
            message: None,
        },
        Response::Approval {
            decision: Decision::Deny,
            message: Some("Not that one".to_owned()),
        },
        Response::Question {
            answers: BTreeMap::from([("q1".to_owned(), vec!["Yes".to_owned()])]),
        },
        Response::Plan {
            decision: PlanDecision::Implement,
        },
    ];
    (responses.into_iter())
        .map(|response| Request::Respond {
            host: host(),
            respond: RespondParams {
                thread_id: thread.clone(),
                request_id: RequestId("request-1".to_owned()),
                response,
            },
        })
        .collect()
}

/// One of each act on a terminal.
fn acts() -> Vec<Request> {
    let grid = Size {
        cols: 80,
        rows: 24,
        cell_width_px: 9,
        cell_height_px: 18,
    };
    let acts = [
        Act::Attach { grid },
        Act::Type {
            text: "ls\n".to_owned(),
        },
        Act::Key {
            key: "ctrl+c".to_owned(),
        },
        Act::Paste {
            text: "pasted".to_owned(),
        },
        Act::Click { col: 1, row: 2 },
        Act::Wheel {
            rows: -3,
            col: 4,
            row: 10,
        },
        Act::Resize { grid },
        Act::Detach,
        Act::Watch,
        Act::Unwatch,
        Act::Close,
    ];
    (acts.into_iter())
        .map(|act| Request::Terminal {
            host: host(),
            terminal: Handle("term_1".to_owned()),
            act,
        })
        .collect()
}

/// A build of an older release than this one's, made from another commit.
fn older() -> Result<Build, Failed> {
    Ok(Build {
        release: "1.9.0".parse()?,
        commit: "0123456789abcdef0123456789abcdef01234567".parse()?,
    })
}

/// One of each error no live run of the fixtures meets.
pub fn errors() -> Vec<PhoneError> {
    vec![
        PhoneError::WrongKey {
            expected: host(),
            found: DeviceId::from_bytes([8; 32]),
        },
        PhoneError::BadProof,
        PhoneError::Refused(Failure::new(
            ErrorCode::NotInPool,
            "This device was removed from the pool.",
        )),
        PhoneError::Refused(Failure::new(
            ErrorCode::UnknownDevice,
            "No device of the pool has that key.",
        )),
        PhoneError::Refused(Failure::new(
            ErrorCode::WrongKey {
                found: DeviceId::from_bytes([8; 32]),
            },
            "Another key answers at that host's address.",
        )),
        PhoneError::UnknownDevice(host()),
        PhoneError::NotAHost(host()),
        PhoneError::NoHost,
        PhoneError::NoAnswer,
        PhoneError::Service {
            service: Service::Terminals,
            detail: "offline".to_owned(),
        },
        PhoneError::File("/tmp/photo.jpg: no such file".to_owned()),
        PhoneError::Service {
            service: Service::Workspace,
            detail: "main has no .koyo/ environment. An agent can set one up.".to_owned(),
        },
        PhoneError::Request("expected value".to_owned()),
        PhoneError::Failed("couldn't start a thread".to_owned()),
        PhoneError::Service {
            service: Service::App,
            detail: "Koyo's app couldn't be reached: app isn't running on that host.".to_owned(),
        },
    ]
}

/// A pool with a device in each state, and a host's services in each of theirs, as a phone that
/// joined it once lists it: the connected Mac runs an older build, which its workspace service
/// is behind as, and the connected server answers with its terminal service down.
pub fn every_state() -> Result<Update, Failed> {
    let build = crate::build()?;
    let device = |at: u8, name: &str, address: Option<&str>, state| -> Result<Device, Failed> {
        Ok(Device {
            key: DeviceId::from_bytes([at; 32]),
            name: name.parse()?,
            address: address.map(str::parse).transpose()?,
            build: build.clone(),
            system: match at {
                1 | 6 => System::Ios,
                4 => System::Linux,
                _ => System::MacOs,
            },
            state,
            services: BTreeMap::new(),
        })
    };
    let mut connected = device(
        2,
        "koyo-macbook",
        Some("100.101.102.103:6278"),
        DeviceState::Connected,
    )?;
    connected.build = older()?;
    connected.services = BTreeMap::from([
        (Service::Terminals, ServiceState::Online),
        (Service::Chats, ServiceState::Offline),
        (Service::Workspace, ServiceState::Behind { build: older()? }),
        (Service::App, ServiceState::Offline),
    ]);
    let mut buildbox = device(4, "buildbox", Some("100.64.0.4:6278"), DeviceState::Connected)?;
    buildbox.services = BTreeMap::from([(Service::Terminals, ServiceState::Down)]);
    let devices = vec![
        device(1, "iPhone", None, DeviceState::ThisDevice)?,
        connected,
        device(
            3,
            "koyo-studio",
            Some("[fd7a:115c:a1e0::3]:6278"),
            DeviceState::Offline,
        )?,
        buildbox,
        device(6, "iPad", None, DeviceState::NotAHost)?,
        device(
            7,
            "buildbox-2",
            Some("100.64.0.7:6278"),
            DeviceState::Reconnecting,
        )?,
        device(
            8,
            "koyo-air",
            Some("100.64.0.8:6278"),
            DeviceState::SetUpAgain,
        )?,
    ];
    Ok(Update::State(State::Member { devices, joins: 1 }))
}
