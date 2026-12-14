//! What the phone hands the app as it changes: its state (`state`), the pool's projects and a
//! host's lists followed, an open thread as it is now and the text that streams into it, an
//! attached terminal's screen, and what's followed of the pool's Macs: a worktree's layout, a
//! Mac's branch prefix and its look. Plain data that serializes, so it crosses a C boundary as
//! JSON, a screen as its packed bytes.

use std::collections::HashMap;

use koyo_agent_wire::details::{self, Preview, call, opens};
use koyo_agent_wire::protocol::ids::{ItemId, RunId, ThreadId};
use koyo_agent_wire::protocol::model::{Beside, Item, ItemBody, Run, Thread, ThreadSummary};
use koyo_agent_wire::protocol::requests::Request;
use koyo_agent_wire::replica::Replica;
use koyo_agent_wire::timeline::{self, Row, RowKind, WorkFold};
use koyo_agent_wire::verbosity::{Shows, Verbosity, chosen, stands_alone};
use koyo_agent_wire::words::work_line;
use koyo_app_api::Look;
use koyo_gateway_wire::DeviceId;
use koyo_term_api::{Handle, TerminalSummary};
use koyo_workspace_api::{Prefix, WorktreeId};
use serde::{Deserialize, Serialize};

use crate::macs::Layout;
use crate::projects::Project;
use crate::said::{Words, said};
use crate::state::State;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Update {
    State(State),
    /// The pool's projects as one list (`projects`), as they are now: a host followed since
    /// `Request::Projects` listed its projects or a project's worktrees, one added, removed or
    /// changed there by any device, or the host was removed.
    Projects(Vec<Project>),
    /// `host`'s threads, watched since `Request::Threads`, as they are now.
    Threads {
        host: DeviceId,
        threads: Vec<ThreadSummary>,
    },
    /// `host`'s terminals, followed since `Request::Terminals`, as they are now.
    Terminals {
        host: DeviceId,
        terminals: Vec<TerminalSummary>,
    },
    /// A thread open on `host` (`Request::OpenThread`), as it is now: as it opens, and again
    /// each time anything of it but the text streaming into an item changes, or the verbosity
    /// does.
    Thread {
        host: DeviceId,
        thread: Box<ThreadView>,
    },
    /// `text` grew at the end of `item` of `thread`, open on `host`: an answer or a thought as
    /// the agent streams it, which changes nothing else of the thread. It grows the item as the
    /// `Thread` before it holds it; the next `Thread` holds it grown.
    ThreadAppended {
        host: DeviceId,
        thread: ThreadId,
        item: ItemId,
        text: String,
    },
    /// A terminal attached on `host` lost its connection, and takes no keys until it's attached
    /// again (`attached` false), or was attached again (`attached` true).
    TerminalLink {
        host: DeviceId,
        terminal: Handle,
        attached: bool,
    },
    /// A terminal attached on `host` was closed there, by another device or this one, or while
    /// this phone was away: it's let go, and its screen leaves (D13).
    TerminalClosed {
        host: DeviceId,
        terminal: Handle,
    },
    /// A terminal attached on `host` (`Request::Attach`) shows a new screen: the engine's frame,
    /// packed (`packed`). Sent only when the screen changed, at most once a display refresh.
    Frame {
        host: DeviceId,
        terminal: Handle,
        packed: Vec<u8>,
    },
    /// The layout of the worktree `worktree` current on `host`, followed since
    /// `Request::Layout`, as it is now: the Mac's tabs, or none while it has none (no Mac holds
    /// its project, or that Mac's app can't be reached), when its sessions stand alone.
    Layout {
        host: DeviceId,
        worktree: WorktreeId,
        layout: Option<Layout>,
    },
    /// What new branches go under on the Mac `host`, followed since `Request::Settings`, as it
    /// is now: none while its app can't be reached, when New Worktree takes the default.
    Settings {
        host: DeviceId,
        branch_prefix: Option<Prefix>,
    },
    /// How terminals look on the Mac `host`, followed since `Request::Look`, as it is now: none
    /// while its app can't be reached.
    Look { host: DeviceId, look: Option<Look> },
}

/// An open thread as the phone shows it: what it holds, and its rows (`docs/chat.md` 5.3), which
/// name the runs, items and requests by their places here, each with what it says.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ThreadView {
    pub id: ThreadId,
    pub thread: Thread,
    pub beside: Beside,
    pub runs: Vec<Run>,
    pub items: Vec<Item>,
    pub requests: Vec<Request>,
    pub rows: Vec<Shown>,
}

/// A row of an open thread, what it says as the Mac's timeline says it, and the items of work
/// it shows, each with how much of it shows until a person opens it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Shown {
    #[serde(flatten)]
    pub row: Row,
    pub words: Words,
    pub work: Vec<WorkShown>,
}

/// An item of work a row shows, by its place in the thread's items: of a row of work, each it
/// groups; of a settled run's fold, each its lines are of, in their order. With it, as the Mac's
/// timeline has them (`koyo_agent_wire::details`): its line, whether it has anything to show
/// under it, what an MCP tool was given, and the few lines of what it printed that show until
/// it's opened, if those leave some out.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkShown {
    pub item: usize,
    pub shows: Shows,
    pub line: String,
    pub opens: bool,
    pub call: Option<String>,
    pub preview: Option<Preview>,
}

impl ThreadView {
    /// `replica` as it is now, laid out as the Mac lays it out at `verbosity`: a settled run's
    /// work folded behind its line when it folds turns, and an item of work alone in a row when
    /// it shows more than its line.
    pub fn of(replica: &Replica, verbosity: Verbosity) -> ThreadView {
        let alone = |item: &Item| stands_alone(item, verbosity);
        let (fold, folded) = if verbosity.fold_turns {
            let opened = timeline::rows(replica, |_| WorkFold::Open, alone);
            (WorkFold::Closed, work_by_run(replica, &opened))
        } else {
            (WorkFold::None, HashMap::new())
        };
        let rows = (timeline::rows(replica, |_| fold, alone).into_iter())
            .map(|row| Shown {
                words: said(&row, replica),
                work: work_shown(&row, replica, &folded, verbosity),
                row,
            })
            .collect();
        ThreadView {
            id: replica.thread.id.clone(),
            thread: replica.thread.clone(),
            beside: replica.beside,
            runs: replica.runs.clone(),
            items: replica.items.clone(),
            requests: replica.requests.clone(),
            rows,
        }
    }
}

/// The items of work `row` of `replica` shows, `folded` each run's work as its fold shows it;
/// each as it shows at `verbosity`.
fn work_shown(
    row: &Row,
    replica: &Replica,
    folded: &HashMap<&RunId, Vec<usize>>,
    verbosity: Verbosity,
) -> Vec<WorkShown> {
    let items: Vec<usize> = match &row.kind {
        RowKind::Work { items } => items.clone(),
        RowKind::Fold { run } => (replica.runs.get(*run))
            .and_then(|run| folded.get(&run.id))
            .cloned()
            .unwrap_or_default(),
        _ => Vec::new(),
    };
    let cwd = replica.thread.cwd.as_str();
    (items.into_iter())
        .filter_map(|at| {
            let item = replica.items.get(at)?;
            let tool = match &item.body {
                ItemBody::Tool(tool) => Some(tool),
                _ => None,
            };
            Some(WorkShown {
                item: at,
                shows: chosen(item, verbosity),
                line: work_line(item, cwd),
                opens: opens(item),
                call: tool.and_then(call),
                preview: tool.and_then(details::preview),
            })
        })
        .collect()
}

/// The places in `replica`'s items of each run's work, by the run, in the order its rows show it
/// in `opened`, the replica's rows with every run's work out in the open: what the run's fold
/// shows once it's settled, gathered in one pass over them all.
fn work_by_run<'a>(replica: &'a Replica, opened: &[Row]) -> HashMap<&'a RunId, Vec<usize>> {
    let mut work: HashMap<&RunId, Vec<usize>> = HashMap::new();
    let places = (opened.iter())
        .filter_map(|row| match &row.kind {
            RowKind::Work { items } => Some(items),
            _ => None,
        })
        .flatten();
    for &at in places {
        if let Some(item) = replica.items.get(at) {
            work.entry(&item.run_id).or_default().push(at);
        }
    }
    work
}
