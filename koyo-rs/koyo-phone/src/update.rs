//! What the phone hands the app as it changes: its state (`state`), the home as one tree
//! (`home`), an open thread as it is now and the text that streams into it, an attached
//! terminal's screen, and what's followed of the pool's Macs: a worktree's layout, a Mac's branch
//! prefix and its look; and what's followed of a worktree's checkout. Plain data that serializes,
//! so it crosses a C boundary as JSON, a screen as its packed bytes.

use std::collections::HashMap;

use koyo_chat_api::activity::Activity;
use koyo_chat_api::details::{self, Preview, call, opens, patch_counts, patch_of};
use koyo_chat_api::ids::{ItemId, RunId, ThreadId};
use koyo_chat_api::model::{Item, ItemBody, Run, Text, Thread, ThreadSummary, Tool};
use koyo_chat_api::requests::Request;
use koyo_chat_api::replica::Replica;
use koyo_chat_api::seen::Seen;
use koyo_chat_api::timeline::{self, Row, RowKind, WorkFold};
use koyo_chat_api::verbosity::{Shows, Verbosity, chosen, stands_alone};
use koyo_chat_api::words::{held_queue, work_line};
use koyo_chat_api::work::Work;
use koyo_app_api::Look;
use koyo_app_api::accounts::PickableAccount;
use koyo_themes::{Colors, Theme, Ui};
use koyo_pool_api::DeviceId;
use koyo_term_api::{Handle, TerminalSummary};
use koyo_workspace_api::{Prefix, WorktreeId};
use serde::{Deserialize, Serialize};

use crate::checkouts::Checkout;
use crate::home::Home;
use crate::info::Info;
use crate::layouts::Layout;
use crate::said::{Words, said};
use crate::state::State;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Update {
    State(State),
    /// The home as it is now (`home`), once it took something of every host of the pool: what
    /// each answered last of each part, kept until it answers again, or what the phone's folder
    /// kept of it; then again each time it's other than the one before.
    Home(Box<Home>),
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
    /// The layout of the worktree `worktree` current on `host`, handed on unasked for each
    /// worktree of the home, from the answers the home is made of, before the home that lists it,
    /// and again each time it changes (`layouts`): the tabs of the app of the Mac where its
    /// project lives, as it listed them last, none where it lists none; or none, when its
    /// sessions stand alone: no Mac holds its project, or that Mac's app never answered. Nothing
    /// is handed on before the home is.
    Layout {
        host: DeviceId,
        worktree: WorktreeId,
        layout: Option<Layout>,
    },
    /// What the checkout of the worktree `worktree` on `host` changed, how its branch stands and
    /// its pull request, followed since `Request::Checkout`, as they are now: none while it can't
    /// be followed, and while the host has no checkout of it among its own files, as of a worktree
    /// in a container.
    Checkout {
        host: DeviceId,
        worktree: WorktreeId,
        checkout: Option<Checkout>,
    },
    /// What new branches go under on the Mac `host`, and the themes it picked, followed since
    /// `Request::Settings`, as they are now: none while its app can't be reached, when New
    /// Worktree takes the default.
    Settings {
        host: DeviceId,
        branch_prefix: Option<Prefix>,
        themes: Option<PickedThemes>,
    },
    /// The theme of the Mac `host`, followed since `Request::Look`, as it is now: what its app
    /// said last stays while it can't be reached.
    Look { host: DeviceId, look: Box<Themed> },
    /// The accounts of the Mac `host`, Claude's first, each with its usage as last read and what
    /// `Request::PickAccount` names it by, followed since `Request::Accounts`, as they are now:
    /// what its app said last stays while it can't be reached.
    Accounts {
        host: DeviceId,
        accounts: Vec<PickableAccount>,
    },
}

/// A thread in its host's list, with what goes on in it as the Mac's row of it says.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ListedThread {
    #[serde(flatten)]
    pub summary: ThreadSummary,
    pub activity: Activity,
}

impl From<ThreadSummary> for ListedThread {
    fn from(summary: ThreadSummary) -> ListedThread {
        ListedThread {
            activity: Activity::in_checkout(&summary),
            summary,
        }
    }
}

/// A terminal in its host's list, with what goes on in it as the Mac's row of it says, and what
/// it's called wherever it's shown, which the app shows as it is.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListedTerminal {
    #[serde(flatten)]
    pub summary: TerminalSummary,
    pub activity: Activity,
    /// What it's called (`TerminalRecord::display_title`).
    pub title: String,
}

impl ListedTerminal {
    /// `summary`, with `activity` going on in it.
    pub fn new(summary: TerminalSummary, activity: Activity) -> ListedTerminal {
        ListedTerminal {
            title: summary.record.display_title().to_owned(),
            summary,
            activity,
        }
    }
}

/// An open thread as the phone shows it: what it holds, and its rows (`docs/chat.md` 5.3), which
/// name the runs, items and requests by their places here, each with what it says.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ThreadView {
    pub id: ThreadId,
    pub thread: Thread,
    /// What's at work for it, its turn and what runs beside it.
    pub work: Work,
    /// What its info page shows of it.
    pub info: Info,
    /// What its composer says of the messages its queue holds for a person to let go or take
    /// off, after a stop, a failure or a restart; none while it holds none.
    pub held: Option<String>,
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
/// timeline has them (`koyo_chat_api::details`): its line, whether it has anything to show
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
    #[serde(default)]
    pub added: usize,
    #[serde(default)]
    pub removed: usize,
}

impl ThreadView {
    /// `replica` as it is now, laid out as the Mac lays it out at `verbosity`: a settled run's
    /// work folded behind its line when it folds turns, and an item of work alone in a row when
    /// it shows more than its line; and marked where what a person `back` at it hasn't read starts.
    pub fn of(replica: &Replica, verbosity: Verbosity, back: Option<&Seen>) -> ThreadView {
        let alone = |item: &Item| stands_alone(item, verbosity);
        let (fold, folded) = if verbosity.fold_turns {
            let opened = timeline::rows(replica, |_| WorkFold::Open, alone, None);
            (WorkFold::Closed, work_by_run(replica, &opened))
        } else {
            (WorkFold::None, HashMap::new())
        };
        let rows: Vec<Shown> = (timeline::rows(replica, |_| fold, alone, back).into_iter())
            .map(|row| Shown {
                words: said(&row, replica),
                work: work_shown(&row, replica, &folded, verbosity),
                row,
            })
            .collect();
        let keep = visible_work_payloads(&rows, replica.items.len());
        let items = replica
            .items
            .iter()
            .zip(keep)
            .map(|(item, flags)| {
                slim_item(item, flags & KEEP_OUTPUT != 0, flags & KEEP_PATCH != 0)
            })
            .collect();
        let mut thread = replica.thread.clone();
        thread.swarm = None;
        thread.artifacts.clear();
        thread.orchestrator = None;
        ThreadView {
            id: replica.thread.id.clone(),
            thread,
            work: replica.work(),
            info: Info::of(replica),
            held: held_queue(replica.thread.queue_held, replica.queued().count()),
            runs: replica.runs.clone(),
            items,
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
            let (added, removed) = tool.and_then(patch_of).map_or((0, 0), patch_counts);
            Some(WorkShown {
                item: at,
                shows: chosen(item, verbosity),
                line: work_line(item, cwd),
                opens: opens(item),
                call: tool.and_then(call),
                preview: tool.and_then(details::preview),
                added,
                removed,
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

const KEEP_OUTPUT: u8 = 1;
const KEEP_PATCH: u8 = 2;

/// Returns per-item bitflags indicating whose full output/text (`KEEP_OUTPUT`) or diff patch
/// (`KEEP_PATCH`) are visible immediately in `rows`.
fn visible_work_payloads(rows: &[Shown], item_count: usize) -> Vec<u8> {
    let mut flags = vec![0u8; item_count];
    for shown in rows {
        if matches!(shown.row.kind, RowKind::Fold { .. }) {
            continue;
        }
        for work in &shown.work {
            let Some(slot) = flags.get_mut(work.item) else {
                continue;
            };
            match work.shows {
                Shows::Line => {}
                Shows::Preview => {
                    *slot |= KEEP_PATCH;
                    if work.preview.is_none() {
                        *slot |= KEEP_OUTPUT;
                    }
                }
                Shows::All => {
                    *slot |= KEEP_OUTPUT | KEEP_PATCH;
                }
            }
        }
    }
    flags
}

/// Projects `item` for `ThreadView` or on-demand item lookup, omitting `tool.input` and collapsed
/// work payloads without cloning discarded fields.
pub(crate) fn slim_item(item: &Item, keep_output: bool, keep_patch: bool) -> Item {
    let body = match &item.body {
        ItemBody::Tool(tool) => ItemBody::Tool(Tool {
            name: tool.name.clone(),
            family: tool.family,
            label: tool.label.clone(),
            input: serde_json::Value::Null,
            output: if keep_output {
                tool.output.clone()
            } else {
                None
            },
            exit_code: tool.exit_code,
            patch: if keep_patch {
                tool.patch.clone()
            } else {
                None
            },
            files: tool.files.clone(),
            server: tool.server.clone(),
            images: tool.images.clone(),
        }),
        ItemBody::Reasoning(text) if !keep_output && !item.status.is_open() => {
            let _ = text;
            ItemBody::Reasoning(Text {
                text: String::new(),
                images: Vec::new(),
            })
        }
        other => other.clone(),
    };
    Item {
        id: item.id.clone(),
        thread_id: item.thread_id.clone(),
        run_id: item.run_id.clone(),
        ordinal: item.ordinal,
        status: item.status,
        seq: item.seq,
        at: item.at.clone(),
        body,
    }
}

/// The colour themes a Mac picked, by their ids, for the dark appearance and the light.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PickedThemes {
    pub dark: String,
    pub light: String,
}

/// A Mac's theme as the phone draws it, in each appearance.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Themed {
    pub dark: Scheme,
    pub light: Scheme,
}

/// A theme's colours in one appearance: its terminals', and the interface's drawn from them, as
/// the Mac draws its own (`koyo_themes::Ui`).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Scheme {
    pub colors: Colors,
    pub ui: Ui,
}

impl Scheme {
    fn of(colors: Colors, dark: bool) -> Scheme {
        Scheme {
            colors,
            ui: Ui::of(&colors, dark),
        }
    }
}

impl From<Look> for Themed {
    fn from(look: Look) -> Self {
        Themed {
            dark: Scheme::of(look.dark, true),
            light: Scheme::of(look.light, false),
        }
    }
}

impl Themed {
    /// Koyo's own theme, which every Mac starts on: what the phone draws in until a Mac's comes.
    pub fn own() -> Themed {
        Themed::from(Look {
            dark: Theme::default_for(true).colors,
            light: Theme::default_for(false).colors,
        })
    }
}
