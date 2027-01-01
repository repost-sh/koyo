//! What the crate's tests have hosts list: two hosts, a worktree, and a host's projects as its
//! calls answer them, which the pool's list takes in (`projects::Held`); a chat and a terminal as
//! a host lists them; a Mac's tab and its panes as its app lists them; and a phone's shared state,
//! in a pool of one Mac it never reached, its folder under the checkout's `target/`.

use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use crossbeam_channel::{Sender, bounded};
use koyo_pool_api::{Description, Entry, KeyPair, Pool, Signer as _};
use koyo_rpc::tls::Identity;

use koyo_app_api::ops::shared::{Axis, GroupedTerminal, PaneId, PaneInfo, PaneKind, PaneTree};
use koyo_app_api::ops::tab::TabInfo;
use koyo_chat_api::activity::Activity;
use koyo_chat_api::ids::{ThreadId, Time};
use koyo_chat_api::model::{Beside, Status as ChatStatus, ThreadSummary};
use koyo_pool_api::{Build, DeviceId, System};
use koyo_term_api::{
    Account, Actor, CliChat, CloseAfterExit, Control, Handle, Size, Status, TerminalRecord,
    TerminalSummary, WorktreeRef,
};
use koyo_workspace_api::{self as workspace, Head, Key, WorktreeId};

use crate::layouts::LaidTab;
use crate::phone::{Config, HEARTBEAT};
use crate::projects::Held;
use crate::shared::Shared;
use crate::update::{ListedTerminal, ListedThread};

/// The seed of the key of the Mac a phone's shared state has in its pool.
pub const MAC_SEED: [u8; 32] = [3; 32];

/// Two hosts, the first by its key.
pub fn hosts() -> (DeviceId, DeviceId) {
    (DeviceId::from_bytes([1; 32]), DeviceId::from_bytes([2; 32]))
}

/// The worktree `id` at `path`, on `branch`, after `moves` moves: the main checkout on `main`.
pub fn worktree(id: &str, path: &str, branch: &str, moves: u32) -> workspace::Worktree {
    workspace::Worktree {
        id: WorktreeId(id.to_owned()),
        path: PathBuf::from(path),
        head: Head::Branch(branch.to_owned()),
        main: branch == "main",
        moves,
        moving: None,
        container: None,
    }
}

/// `host` followed, as its calls answer: each of `projects` by its folder and the remote it's
/// known by, which names it too, with the worktrees `host` lists of it.
pub fn answered(
    held: &mut Held,
    host: DeviceId,
    projects: &[(&str, &str, &[&workspace::Worktree])],
) {
    let asked = held.follow(host);
    let listed = (projects.iter())
        .map(|(folder, remote, _)| workspace::Project {
            path: PathBuf::from(folder),
            key: Key::Remote {
                remote: (*remote).to_owned(),
            },
            name: (*remote).to_owned(),
        })
        .collect();
    held.answered(host, listed, asked);
    for (folder, _, worktrees) in projects {
        let worktrees = worktrees.iter().map(|worktree| (*worktree).clone()).collect();
        held.listed(host, PathBuf::from(folder), worktrees, asked);
    }
}

/// The chat `id` working in `cwd`, a tab of it open when `open`, with `activity` going on in it.
pub fn thread(id: &str, cwd: &str, open: bool, activity: Activity) -> Arc<ListedThread> {
    let summary = ThreadSummary {
        id: ThreadId(id.to_owned()),
        cwd: cwd.to_owned(),
        title: format!("Chat {id}"),
        provider: "claude".to_owned(),
        model: None,
        effort: None,
        fast: false,
        permission: None,
        plan: false,
        context_window: None,
        brief: None,
        status: ChatStatus::Idle,
        needs: None,
        beside: Beside::default(),
        queued: 0,
        unread: false,
        tab_open: open,
        updated_at: Time("2026-12-09T10:00:00.000Z".to_owned()),
        said: None,
    };
    Arc::new(ListedThread { summary, activity })
}

/// The terminal `handle` opened in the worktree at `worktree`, if any, the CLI of the chat `chat`
/// running in it, if any.
pub fn terminal(handle: &str, worktree: Option<&str>, chat: Option<&str>) -> TerminalSummary {
    let place = worktree.map(|path| WorktreeRef {
        path: PathBuf::from(path),
        repo_main: PathBuf::from(path),
        branch: Some("main".to_owned()),
    });
    let record = TerminalRecord {
        handle: Handle(handle.into()),
        worktree: place,
        title: None,
        cwd: worktree.unwrap_or("/work").into(),
        runs_in: "/work".into(),
        command: vec![],
        env: BTreeMap::new(),
        account: Account::InUse,
        size: Size::default(),
        created_ms: 1,
        created_by: Actor::system(),
        incarnation: 1,
        pid: Some(42),
        exit: None,
        status: Status::Running,
        status_reason: String::new(),
        last_exit: None,
        progress: None,
        control: Control::default(),
        attached_clients: 0,
        last_output_ms: 1,
        pinned: None,
        chat: chat.map(|id| CliChat {
            provider: "claude".into(),
            id: id.into(),
        }),
        runs: handle.into(),
        process: None,
        close_after_exit: CloseAfterExit::Never,
        version: 1,
    };
    TerminalSummary {
        record,
        preview: String::new(),
    }
}

/// The terminal `handle` of the worktree at `worktree`, as a host lists it, nothing going on in
/// it.
pub fn listed_terminal(handle: &str, worktree: &str) -> Arc<ListedTerminal> {
    let summary = terminal(handle, Some(worktree), None);
    Arc::new(ListedTerminal::new(summary, Activity::default()))
}

/// The pane `pane` a Mac's app lists, of `kind`, showing the terminal `terminal`, the chat `chat`,
/// or neither.
pub fn pane(pane: PaneId, kind: PaneKind, terminal: Option<&str>, chat: Option<&str>) -> PaneInfo {
    PaneInfo {
        pane,
        kind,
        title: format!("pane {pane}"),
        url: (kind == PaneKind::Browser).then(|| "https://koyo.dev".to_owned()),
        file: None,
        terminal: terminal.map(str::to_owned),
        chat: chat.map(str::to_owned),
        focused: false,
        terminals: Vec::new(),
    }
}

/// The terminal group `pane` a Mac's app lists, titled `title`, of `terminals`, showing the first.
pub fn group(pane: PaneId, title: &str, terminals: &[&str]) -> PaneInfo {
    PaneInfo {
        title: title.to_owned(),
        terminals: (terminals.iter())
            .map(|handle| GroupedTerminal {
                terminal: (*handle).to_owned(),
                title: format!("{handle} running"),
            })
            .collect(),
        ..self::pane(pane, PaneKind::TerminalGroup, terminals.first().copied(), None)
    }
}

/// The tab of `panes` a Mac's app lists, side by side, the person at the Mac in `current`, as the
/// phone reads it.
pub fn tab(panes: Vec<PaneInfo>, current: PaneId) -> LaidTab {
    let beside = |first, pane| PaneTree::Split {
        axis: Axis::Row,
        ratio: 0.5,
        first: Box::new(first),
        second: Box::new(pane),
    };
    let layout = (panes.iter().map(|pane| PaneTree::Pane { pane: pane.pane })).reduce(beside);
    LaidTab::from(TabInfo {
        index: 0,
        selected: false,
        layout: layout.unwrap(),
        panes,
        current,
    })
}

/// The build the crate's tests run as.
pub fn build() -> Build {
    Build {
        release: "1.0.0".parse().unwrap(),
        commit: env!("KOYO_COMMIT").parse().unwrap(),
    }
}

/// A phone's shared state, its folder `folder` under the checkout's `target/`, emptied first, in
/// a pool of one Mac it never reached, at an address on this machine nothing listens at: the state,
/// the Mac, and what keeps the phone going, which it stops once dropped.
pub fn shared(folder: &str) -> (Arc<Shared>, DeviceId, Sender<()>) {
    shared_at(folder, SocketAddr::from(([127, 0, 0, 1], 9)), HEARTBEAT)
}

/// A phone's shared state as [`shared`] makes it, its Mac, whose key [`MAC_SEED`] makes, listening
/// at `address`, its heartbeat `heartbeat`.
pub fn shared_at(
    folder: &str,
    address: SocketAddr,
    heartbeat: Duration,
) -> (Arc<Shared>, DeviceId, Sender<()>) {
    let folder = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../target/koyo-phone-tests")
        .join(folder);
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    let mac = KeyPair::from_seed(&MAC_SEED).unwrap();
    let described = Description {
        name: "koyo-macbook".parse().unwrap(),
        address: Some(address),
        system: System::MacOs,
        build: build(),
    };
    let mut pool = Pool::of_one(mac.device(), Entry::signed(&mac, described, 1));
    let key = KeyPair::from_seed(&[9; 32]).unwrap();
    let identity = Identity::from_pkcs8(key.pkcs8()).unwrap();
    let own = Entry::renewed(
        &key,
        Description {
            name: "iPhone".parse().unwrap(),
            address: None,
            system: System::Ios,
            build: build(),
        },
        None,
    );
    pool.merge(&Pool::of_one(key.device(), own.clone()), &|_| true)
        .unwrap();
    let mut config = Config::new(folder, "iPhone".parse().unwrap(), build());
    config.heartbeat = heartbeat;
    config.beat = heartbeat;
    let (going, stop) = bounded(0);
    (Shared::new((key, identity), config, own, pool, stop), mac.device(), going)
}
