//! One of every message, each in every shape it takes at least once.

use std::collections::{BTreeMap, BTreeSet};

use bytes::Bytes;
use koyo_term_wire::{
    Account, Actor, ActorKind, AttachMode, Auth, CliChat, ClientInfo, ClientKind, Control,
    ControlChange, Controller, ErrorCode, ErrorDetails, Event, EventKind, Exit, Handle, Hello,
    IfExists, Input, Lagging, Message, NameFrom, Naming, OpenRequest, Outcome, Output, PROTOCOL,
    Paste, Pinned, Place, Program, Progress, ProtocolError, Request, RequestBody, Response,
    ResponseBody, ScreenCursor, ScreenRead, Selector, SendRequest, Signal, Size, SnapshotChunk,
    Speaks, Status, TerminalRecord, TerminalSummary, Theme, Welcome, WorktreeRef, WorktreeSummary,
};

fn agent() -> Actor {
    Actor {
        kind: ActorKind::Agent,
        id: "claude-code:7f3a".into(),
        label: "Claude Code".into(),
    }
}

fn human() -> Actor {
    Actor {
        kind: ActorKind::Human,
        id: "app".into(),
        label: "you".into(),
    }
}

fn worktree() -> WorktreeRef {
    WorktreeRef {
        path: "/w/feat-x".into(),
        repo_main: "/w/main".into(),
        branch: Some("feat-x".into()),
    }
}

fn record() -> TerminalRecord {
    TerminalRecord {
        held: true,
        handle: Handle("term_01J0000000000000000000000A".into()),
        worktree: Some(worktree()),
        name: "tests".into(),
        title: Some("zsh".into()),
        cwd: "/w/feat-x/crates".into(),
        runs_in: "/w/feat-x".into(),
        command: vec![],
        env: BTreeMap::from([("FOO".to_owned(), "bar".to_owned())]),
        account: Account::InUse,
        size: Size {
            cols: 120,
            rows: 40,
            cell_width_px: 8,
            cell_height_px: 17,
        },
        labels: BTreeSet::from(["agent".to_owned()]),
        created_ms: 1_793_377_725_006,
        created_by: agent(),
        incarnation: 1,
        pid: Some(4242),
        exit: None,
        status: Status::Running,
        status_reason: "command running".into(),
        last_exit: Some(0),
        progress: Some(Progress::Percent(42)),
        control: Control {
            holder: Some(Controller::Agent {
                actor: agent(),
                since_ms: 1_793_377_725_006,
                lease_until_ms: 1_793_377_845_006,
                reason: Some("rerunning tests".into()),
            }),
            observers: vec![human()],
        },
        attached_clients: 2,
        last_output_ms: 1_793_377_725_999,
        pinned: Some(Pinned {
            cols: 120,
            rows: 40,
            by: agent(),
        }),
        chat: Some(chat()),
        name_from: NameFrom::Made,
    }
}

pub(crate) fn chat() -> CliChat {
    CliChat {
        provider: "claude".into(),
        id: "0b5e6f0a-6a3c-4c58-9d0e-0d3a3f0f7a11".into(),
    }
}

pub(crate) fn handle() -> Handle {
    record().handle
}

/// Every request, one of each shape at least.
fn requests() -> Vec<RequestBody> {
    let open = OpenRequest {
        held: true,
        place: Place::Worktree {
            selector: Selector::Branch("feat-x".into()),
            cwd: Some("/w/feat-x/web".into()),
        },
        name: Naming::Exactly("dev".into()),
        program: Some(Program::Argv {
            program: "pnpm".into(),
            args: vec!["dev".into()],
        }),
        env: BTreeMap::new(),
        account: Account::Withheld,
        size: Some(Size::default()),
        labels: BTreeSet::from(["dev-server".to_owned()]),
        if_exists: IfExists::Error,
        respawn: true,
    };
    let mut requests = vec![
        RequestBody::ListWorktrees,
        RequestBody::ListTerminals {
            worktree: Some(Selector::Current),
            status: Some(vec![Status::Idle, Status::NeedsInput]),
        },
        RequestBody::ListTerminals {
            worktree: Some(Selector::Path("/w/main".into())),
            status: None,
        },
        RequestBody::Open(open),
        RequestBody::Attach {
            handle: handle(),
            size: None,
            mode: AttachMode::Observe,
            since_offset: Some(77),
        },
        RequestBody::Detach { handle: handle() },
        RequestBody::Resize {
            handle: handle(),
            size: Size {
                cols: 80,
                rows: 24,
                cell_width_px: 0,
                cell_height_px: 0,
            },
        },
        RequestBody::Pin {
            handle: handle(),
            cells: Some((120, 40)),
        },
        RequestBody::Pin {
            handle: handle(),
            cells: None,
        },
        RequestBody::Rename {
            handle: handle(),
            name: Some("ci".into()),
            title: None,
            labels: Some(BTreeSet::new()),
        },
        RequestBody::Signal {
            handle: handle(),
            signal: Signal::Int,
        },
        RequestBody::Close {
            handle: handle(),
            force: true,
        },
        RequestBody::Claim {
            handle: handle(),
            takeover: true,
            reason: Some("why".into()),
        },
        RequestBody::Release { handle: handle() },
        RequestBody::Renew { handle: handle() },
        RequestBody::Send(SendRequest {
            handle: handle(),
            text: Some("ls -la".into()),
            paste: None,
            keys: vec!["ctrl+c".into(), "up".into()],
            enter: true,
            interrupt: false,
        }),
        RequestBody::ReadScreen { handle: handle() },
        RequestBody::ReadStream {
            handle: handle(),
            since: Some(1 << 33),
            max_bytes: None,
        },
        RequestBody::Theme(Theme {
            foreground: [20, 20, 22],
            background: [250, 250, 250],
            dark: false,
        }),
        RequestBody::Shutdown,
    ];
    requests.extend(crate::reads::opens_and_reads());
    requests
}

/// Every outcome a response carries, answers and errors.
fn responses() -> Vec<Outcome> {
    let mut responses = vec![
        Outcome::Ok(ResponseBody::Worktrees {
            worktrees: vec![WorktreeSummary {
                worktree: worktree(),
                terminals: 3,
                needs_input: 1,
            }],
        }),
        Outcome::Ok(ResponseBody::Terminals {
            terminals: vec![TerminalSummary {
                record: record(),
                preview: "$ ".into(),
            }],
        }),
        Outcome::Ok(ResponseBody::Opened {
            terminal: Box::new(record()),
            existed: false,
        }),
        Outcome::Ok(ResponseBody::Attached {
            terminal: Box::new(record()),
            index: 3,
            offset: 1 << 40,
        }),
        Outcome::Ok(ResponseBody::Control {
            control: Control::default(),
        }),
        Outcome::Ok(ResponseBody::Resized {
            size: Size::default(),
        }),
        Outcome::Ok(ResponseBody::Pinned {
            size: Size::cells(120, 40),
            pinned: Some(Pinned {
                cols: 120,
                rows: 40,
                by: human(),
            }),
        }),
        Outcome::Ok(ResponseBody::Sent { bytes: 7 }),
        Outcome::Ok(ResponseBody::Screen(Box::new(ScreenRead {
            name: "dev".into(),
            title: "vim".into(),
            cols: 80,
            rows: 2,
            alt_screen: true,
            mouse: false,
            cursor: Some(ScreenCursor {
                row: 1,
                col: 4,
                visible: true,
            }),
            frame: 9,
            status: Status::Idle,
            lines: vec!["$ ls".into(), String::new()],
        }))),
        Outcome::Ok(ResponseBody::Stream {
            text: "ok\n".into(),
            next: 1 << 33,
            oldest: 7,
            truncated: true,
        }),
        Outcome::Ok(ResponseBody::Done),
        Outcome::Err(
            ProtocolError::new(ErrorCode::PersonHasControl, "a person has control of tests")
                .with_details(ErrorDetails::Holder {
                    holder: Controller::Human {
                        actor: human(),
                        since_ms: 5,
                        implicit: true,
                    },
                }),
        ),
        Outcome::Err(
            ProtocolError::new(ErrorCode::NameTaken, "taken")
                .with_details(ErrorDetails::Existing { handle: handle() }),
        ),
        Outcome::Err(
            ProtocolError::new(ErrorCode::AmbiguousTerminal, "which").with_details(
                ErrorDetails::Terminals {
                    handles: vec![handle()],
                },
            ),
        ),
        Outcome::Err(
            ProtocolError::new(ErrorCode::AmbiguousWorktree, "which").with_details(
                ErrorDetails::Worktrees {
                    paths: vec!["/a".into(), "/b".into()],
                },
            ),
        ),
        Outcome::Err(ProtocolError::new(ErrorCode::Timeout, "slow").retryable()),
        Outcome::Err(ProtocolError::speaks_other(
            Speaks {
                protocol: PROTOCOL,
                release: "1.8.0".into(),
            },
            PROTOCOL + 1,
        )),
    ];
    responses.extend(crate::reads::read_answers());
    responses
}

/// Every event a terminal has.
fn events() -> Vec<EventKind> {
    vec![
        EventKind::Opened {
            terminal: Box::new(record()),
        },
        EventKind::Renamed {
            name: "x".into(),
            title: Some("t".into()),
            labels: BTreeSet::new(),
        },
        EventKind::Closed,
        EventKind::Spawned {
            pid: 9,
            incarnation: 2,
        },
        EventKind::Exited {
            exit: Exit {
                code: Some(1),
                signal: None,
                daemon_restart: false,
            },
        },
        EventKind::Title {
            title: "✳ Claude Code".into(),
        },
        EventKind::Cwd {
            cwd: "/tmp".into(),
            outside_worktree: true,
        },
        EventKind::Status {
            status: Status::NeedsInput,
            reason: "bell".into(),
            progress: Some(Progress::Error(None)),
        },
        EventKind::Control {
            change: ControlChange::Taken {
                by: agent(),
                from: human(),
                reason: None,
            },
            control: Control::default(),
        },
        EventKind::Control {
            change: ControlChange::HumanTook {
                by: human(),
                implicit: true,
            },
            control: Control::default(),
        },
        EventKind::Control {
            change: ControlChange::Expired { was: agent() },
            control: Control::default(),
        },
        EventKind::Size {
            size: Size::default(),
            pinned: None,
        },
        EventKind::Size {
            size: Size::cells(200, 60),
            pinned: Some(Pinned {
                cols: 200,
                rows: 60,
                by: agent(),
            }),
        },
        EventKind::Notification {
            title: "Claude Code".into(),
            body: "needs your input".into(),
        },
        EventKind::Bell,
        EventKind::Refused {
            error: ProtocolError::new(ErrorCode::ControlRequired, "observers can't type"),
        },
    ]
}

/// Every message the protocol has.
pub(crate) fn every_message() -> Vec<Message> {
    let (requests, responses, events) = (requests(), responses(), events());

    let mut messages = vec![
        Message::Hello(Hello {
            protocol: PROTOCOL,
            client: ClientInfo {
                kind: ClientKind::Relay,
                name: "claude-code".into(),
                version: "1.8.0".into(),
                pid: 77,
                session: Some("s1".into()),
            },
            auth: Auth::Token(serde_bytes::ByteBuf::from(vec![1, 2, 3])),
            capabilities: vec!["snapshot_v1".into()],
            cwd: Some("/w/feat-x".into()),
        }),
        Message::Hello(Hello {
            protocol: PROTOCOL,
            client: ClientInfo {
                kind: ClientKind::App,
                name: "koyo".into(),
                version: "0.1.0".into(),
                pid: 1,
                session: None,
            },
            auth: Auth::None,
            capabilities: vec![],
            cwd: None,
        }),
        Message::Welcome(Welcome {
            protocol: PROTOCOL,
            release: "1.8.0".into(),
            daemon_version: "6".into(),
            client_id: 12,
            actor: agent(),
            features: vec!["log_v1".into()],
        }),
        Message::Output(Output {
            index: 1,
            offset: u64::MAX,
            bytes: Bytes::from_static(b"\x1b[31mred\x1b[0m"),
        }),
        Message::Input(Input {
            index: 2,
            bytes: Bytes::from_static(b"\x03"),
        }),
        Message::Snapshot(SnapshotChunk {
            index: 3,
            offset: 10,
            chunk: 1,
            of: 2,
            bytes: Bytes::from(vec![0u8; 70_000]),
        }),
        Message::Lagging(Lagging { index: 4 }),
        Message::Paste(Paste {
            index: 5,
            text: "multi\nline ✳".into(),
        }),
    ];
    messages.extend(requests.into_iter().enumerate().map(|(req, body)| {
        Message::Request(Request {
            req: req as u32,
            body,
        })
    }));
    messages.extend(responses.into_iter().enumerate().map(|(req, outcome)| {
        Message::Response(Response {
            req: req as u32,
            outcome,
        })
    }));
    messages.extend(events.into_iter().map(|kind| {
        Message::Event(Event {
            handle: handle(),
            kind,
        })
    }));
    messages
}
