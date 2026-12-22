//! The Mac's app of a host of the phone's tests, which `tests/phone` starts too: the app's
//! stand-in (`koyo_app_api::stand_in`) on the host's control folder, where the host's gateway
//! passes the phone's calls, holding the layout of one worktree, two tabs, the first split
//! between a terminal and a chat at work, the second a terminal, which the phone's pane
//! operations change as the Mac's would: a split puts the new pane beside the one split, a close
//! takes a pane or a tab out and keeps it to bring back, a move reorders the tabs, an attach puts a
//! terminal of its own back in the worktree's terminal group and a detach takes one of the group
//! out into a tab of its own (`groups`); and which the person at the Mac changes too, splitting a
//! pane, showing a terminal in a tab of its own, or opening a tab of a chat beside the worktree's
//! terminal group, which shows its terminals one at a time.
//! It lists that worktree's tabs by its id, as the Mac lists every worktree's (`tab_list` with
//! `all`), each other worktree of the host's listing none, and none of the person's own pages,
//! which the phone asks to be left out (`persons`).
//! Every change is sent to the layout's followers, as the Mac sends one. It says what new branches go under,
//! `me`, and a theme of its own in each appearance; it lists the projects and
//! the spaces it's told to (`MacApp::lists`), and none before; and it tells its caller each call
//! it answered, a follow's reads among them, with who made it. It quits, ending every connection
//! to it, and opens again with its windows as they were (`MacApp::quit`), as the Mac's app does.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use koyo_app_api::ops::project::{ProjectList, ProjectListOutput};
use koyo_app_api::ops::settings::SettingsGet;
use koyo_app_api::ops::shared::{
    Axis, Edge, GroupedTerminal, PaneInfo, PaneKind, PanePlace, PaneTree,
};
use koyo_app_api::ops::tab::{TabInfo, TabList, TabListOutput, WorktreeTabs};
use koyo_app_api::accounts::PickableAccounts;
use koyo_app_api::rpc::FollowLook;
use koyo_app_api::stand_in::{Answer, Call};
use koyo_app_api::{ControlError, Details, ErrorCode};
use koyo_workspace_control::WorktreeId;
use serde_json::{Value, json};

use crate::groups::{group_leaves, group_shows, group_tab, own_tab, pane};
use crate::accounts;
use crate::host::Failed;
use crate::look::Themes;
use crate::running::Running;
use crate::settings::settings;
use crate::tree::{beside, without};


/// The title of the chat at work in the first tab, which a close stops.
pub const AT_WORK: &str = "Fix the login";

/// The Mac's app, serving until it's dropped.
pub struct MacApp {
    app: Running,
    layout: Arc<Mutex<Panes>>,
    answered: Receiver<Call>,
    /// Its data folder.
    data: PathBuf,
}

/// The Mac's app once it quit: its windows as they were, which it opens again with.
pub struct Quit {
    layout: Arc<Mutex<Panes>>,
    data: PathBuf,
}

impl Quit {
    /// Opens the app again, its windows as they were when it quit.
    pub fn reopen(self) -> Result<MacApp, Failed> {
        MacApp::serve(&self.data, self.layout)
    }
}

/// The worktree's tabs, and what a close keeps to bring back.
struct Panes {
    worktree: PathBuf,
    /// The worktree, by its id, as the host's workspace service names it.
    id: WorktreeId,
    tabs: Vec<TabInfo>,
    next_pane: u64,
    next_close: u64,
    /// Each close kept, by the number `tab_reopen` takes: the tabs as they were before it.
    kept: Vec<(u64, Vec<TabInfo>)>,
    /// The projects and the spaces the Mac lists, once it's told them.
    sidebar: Option<ProjectListOutput>,
    /// The themes the Mac draws in, its own until it's told others.
    themes: Themes,
    /// The accounts it shows.
    accounts: PickableAccounts,
}

impl MacApp {
    /// The app of the data folder `data`, holding the layout of the worktree at `worktree`,
    /// known by `id`.
    pub fn start(data: &Path, worktree: &Path, id: &WorktreeId) -> Result<MacApp, Failed> {
        MacApp::serve(data, Arc::new(Mutex::new(Panes::of(worktree, id))))
    }

    /// Quits: every connection to it ends, and its windows are kept to open it again with.
    pub fn quit(self) -> Quit {
        self.app.stop();
        Quit {
            layout: Arc::clone(&self.layout),
            data: self.data.clone(),
        }
    }

    /// The app of the data folder `data`, its windows `layout`.
    fn serve(data: &Path, layout: Arc<Mutex<Panes>>) -> Result<MacApp, Failed> {
        let held = Arc::clone(&layout);
        let (nudge, nudged) = channel::<()>();
        let (told, answered) = channel();
        let answer: Answer = Arc::new(move |call: &Call| {
            let _ = told.send(call.clone());
            let mut panes = held.lock().unwrap_or_else(PoisonError::into_inner);
            let (said, changed) = panes.answer(call)?;
            if changed {
                let _ = nudge.send(());
            }
            Ok(said)
        });
        let app = Running::start(data, answer, nudged)?;
        Ok(MacApp {
            app,
            layout,
            answered,
            data: data.to_owned(),
        })
    }

    /// The next call of `operation` the app answered within `wait`, or a read of it a follow
    /// made: what it was asked, and by whom.
    pub fn answered(&self, operation: &str, wait: Duration) -> Option<Call> {
        loop {
            let call = self.answered.recv_timeout(wait).ok()?;
            if call.operation == operation {
                return Some(call);
            }
        }
    }

    /// Splits the first tab's first pane on the Mac itself, a terminal below it, as the person
    /// at the Mac does: the layout's followers are sent it.
    pub fn split_here(&self) {
        let mut panes = self.layout.lock().unwrap_or_else(PoisonError::into_inner);
        let first = panes.tabs[0].panes[0].pane;
        let new = panes.split(first, Edge::Bottom, PaneKind::Terminal, Some("term_mac"), None);
        drop(panes);
        if new.is_ok() {
            self.app.push::<TabList>();
        }
    }

    /// Lists `listed`, its projects and its spaces, from now on: the projects' followers are
    /// sent it.
    pub fn lists(&self, listed: ProjectListOutput) {
        let mut panes = self.layout.lock().unwrap_or_else(PoisonError::into_inner);
        panes.sidebar = Some(listed);
        drop(panes);
        self.app.push::<ProjectList>();
    }

    /// Picks the themes of Koyo's `dark` and `light` name, as the person at the Mac does: the
    /// look's and the settings' followers are sent them.
    pub fn pick_themes(&self, dark: &str, light: &str) -> Result<(), ControlError> {
        let mut panes = self.layout.lock().unwrap_or_else(PoisonError::into_inner);
        panes.themes.pick(Some(dark), Some(light))?;
        drop(panes);
        self.app.push::<FollowLook>();
        self.app.push::<SettingsGet>();
        Ok(())
    }

    /// Shows the terminal `handle` in a tab of its own on the Mac, the first, as the person at
    /// the Mac opens a terminal another device made: the layout's followers are sent it.
    pub fn show_first(&self, handle: &str) {
        let mut panes = self.layout.lock().unwrap_or_else(PoisonError::into_inner);
        panes.open_first(handle);
        drop(panes);
        self.app.push::<TabList>();
    }

    /// Opens a tab on the Mac, the last, of the chat `thread-2` beside the worktree's terminal
    /// group of `zsh`, `web` and `tests`, in that order, showing `zsh`, as the person at the Mac
    /// does: the layout's followers are sent it.
    pub fn show_group(&self) {
        let mut panes = self.layout.lock().unwrap_or_else(PoisonError::into_inner);
        panes.open_group();
        drop(panes);
        self.app.push::<TabList>();
    }
}

impl Panes {
    /// The layout of the worktree at `worktree`, known by `id`, as the app starts.
    fn of(worktree: &Path, id: &WorktreeId) -> Panes {
        let pane = |id, kind, title: &str, terminal: Option<&str>, chat: Option<&str>| PaneInfo {
            terminal: terminal.map(str::to_owned),
            chat: chat.map(str::to_owned),
            focused: id == 1,
            ..pane(id, kind, title)
        };
        let split = TabInfo {
            index: 0,
            selected: true,
            layout: PaneTree::Split {
                axis: Axis::Row,
                ratio: 0.6,
                first: Box::new(PaneTree::Pane { pane: 1 }),
                second: Box::new(PaneTree::Pane { pane: 2 }),
            },
            panes: vec![
                pane(1, PaneKind::Terminal, "zsh", Some("term_1"), None),
                pane(2, PaneKind::Chat, AT_WORK, None, Some("thread-1")),
            ],
            current: 1,
        };
        let alone = TabInfo {
            index: 1,
            selected: false,
            layout: PaneTree::Pane { pane: 3 },
            panes: vec![pane(3, PaneKind::Terminal, "server", Some("term_2"), None)],
            current: 3,
        };
        Panes {
            worktree: worktree.to_owned(),
            id: id.clone(),
            tabs: vec![split, alone],
            next_pane: 4,
            next_close: 1,
            kept: Vec::new(),
            sidebar: None,
            themes: Themes::new(),
            accounts: accounts::listed(),
        }
    }

    /// What `call` is answered, and whether it changed the layout.
    fn answer(&mut self, call: &Call) -> Result<(Value, bool), ControlError> {
        let input = &call.input;
        let pane = input["pane"].as_u64().unwrap_or_default();
        let (said, changes) = match call.operation {
            "tab_list" => (serde_json::to_value(self.listed()), false),
            "settings_get" => (serde_json::to_value(settings(&self.themes)), false),
            "settings_set" => {
                let named = |field: &str| input[field].as_str();
                let changed = self.themes.pick(named("darkTheme"), named("lightTheme"))?;
                (serde_json::to_value(settings(&self.themes)), changed)
            }
            "accounts" => (serde_json::to_value(&self.accounts), false),
            "account_pick" => (accounts::pick(&mut self.accounts, input)?, true),
            "look" => (serde_json::to_value(self.themes.look), false),
            "project_list" => {
                let listed = self.sidebar.as_ref().ok_or_else(|| {
                    ControlError::internal("the Mac's stand-in lists no projects yet")
                })?;
                (serde_json::to_value(listed), false)
            }
            "tab_open" if input["split"].is_object() => {
                let pane = input["split"]["pane"].as_u64().unwrap_or_default();
                let edge = serde_json::from_value(input["split"]["edge"].clone())
                    .map_err(|error| ControlError::invalid_input(error.to_string()))?;
                let kind = if input["chat"].is_string() {
                    PaneKind::Chat
                } else {
                    PaneKind::Terminal
                };
                let terminal = input["terminal"].as_str();
                let placed = self.split(pane, edge, kind, terminal, input["chat"].as_str())?;
                (serde_json::to_value(placed), true)
            }
            "pane_close" | "tab_close" => {
                let discards = input["discard"].as_bool() == Some(true);
                let closed = self.close(pane, call.operation == "tab_close", discards)?;
                (Ok(json!({ "reopen": closed })), true)
            }
            "tab_reopen" => {
                let closed = input["closed"].as_u64().unwrap_or_default();
                (serde_json::to_value(self.reopen(closed)?), true)
            }
            "tab_move" => {
                let to = input["to"].as_u64().unwrap_or_default() as usize;
                (serde_json::to_value(self.move_tab(pane, to)?), true)
            }
            "pane_attach" => (serde_json::to_value(self.attach(pane)?), true),
            "pane_detach" => {
                let handle = input["terminal"].as_str().ok_or_else(|| {
                    ControlError::internal("the Mac's stand-in detaches only a group's terminal")
                })?;
                (serde_json::to_value(self.detach(pane, handle)?), true)
            }
            other => {
                let unasked = format!("the Mac's stand-in answers no {other}");
                return Err(ControlError::internal(unasked));
            }
        };
        let said = said.map_err(|error| ControlError::internal(error.to_string()))?;
        Ok((said, changes))
    }

    /// The worktree's tabs, by its id, and none of the person's own pages, which the phone asks
    /// to be left out.
    fn listed(&self) -> TabListOutput {
        TabListOutput {
            worktrees: vec![WorktreeTabs {
                path: self.worktree.display().to_string(),
                worktree: self.id.0.clone(),
                tabs: self.tabs.clone(),
            }],
            persons: None,
        }
    }

    /// Where `pane` is: its tab's place.
    fn tab_of(&self, pane: u64) -> Result<usize, ControlError> {
        (self.tabs.iter())
            .position(|tab| tab.panes.iter().any(|info| info.pane == pane))
            .ok_or_else(|| ControlError::not_found(format!("No pane {pane}.")))
    }

    fn placed(&self, pane: u64) -> Result<PanePlace, ControlError> {
        Ok(PanePlace {
            pane,
            tab: self.tab_of(pane)? as u32,
            worktree: self.worktree.display().to_string(),
        })
    }

    /// Puts a new pane showing `terminal` or `chat` at `edge` of `pane`.
    fn split(
        &mut self,
        pane: u64,
        edge: Edge,
        kind: PaneKind,
        terminal: Option<&str>,
        chat: Option<&str>,
    ) -> Result<PanePlace, ControlError> {
        let at = self.tab_of(pane)?;
        let new = self.next_pane;
        self.next_pane += 1;
        let tab = &mut self.tabs[at];
        tab.layout = beside(tab.layout.clone(), pane, new, edge);
        tab.panes.push(PaneInfo {
            terminal: terminal.map(str::to_owned),
            chat: chat.map(str::to_owned),
            ..crate::groups::pane(new, kind, chat.map_or("zsh", |_| "New chat"))
        });
        self.placed(new)
    }

    /// Closes `pane`, or its whole tab, refused while that would stop the chat at work unless
    /// `discards`: the number that brings it back.
    fn close(&mut self, pane: u64, tab: bool, discards: bool) -> Result<u64, ControlError> {
        let at = self.tab_of(pane)?;
        let closing: Vec<&PaneInfo> = (self.tabs[at].panes.iter())
            .filter(|info| tab || info.pane == pane)
            .collect();
        if !discards && closing.iter().any(|info| info.title == AT_WORK) {
            return Err(ControlError::new(
                ErrorCode::ChatAtWork,
                "Closing it would stop a chat at work.",
            )
            .with_details(Details::Chats {
                chats: vec![AT_WORK.to_owned()],
            }));
        }
        let number = self.next_close;
        self.next_close += 1;
        self.kept.push((number, self.tabs.clone()));
        self.take(at, pane, tab);
        Ok(number)
    }

    /// Takes `pane` out of the tab at `at`, or the whole tab, with `tab` or as its only pane.
    fn take(&mut self, at: usize, pane: u64, tab: bool) {
        let only = self.tabs[at].panes.len() == 1;
        if tab || only {
            self.tabs.remove(at);
        } else {
            let open = &mut self.tabs[at];
            open.layout = without(open.layout.clone(), pane).unwrap_or(PaneTree::Pane { pane });
            open.panes.retain(|info| info.pane != pane);
        }
        self.renumber();
    }

    /// Puts `pane`, a terminal of its own, back in the worktree's terminal group, the last of its
    /// terminals and the one it shows, out of its split or with its tab; with no group, the pane
    /// becomes the group. Refused for a pane that isn't a terminal of its own.
    fn attach(&mut self, pane: u64) -> Result<PanePlace, ControlError> {
        let at = self.tab_of(pane)?;
        let own = (self.tabs[at].panes.iter().enumerate()).find_map(|(place, info)| {
            match (info.pane == pane, &info.kind, &info.terminal) {
                (true, PaneKind::Terminal, Some(handle)) => {
                    let title = info.title.clone();
                    Some((
                        place,
                        GroupedTerminal {
                            terminal: handle.clone(),
                            title,
                        },
                    ))
                }
                _ => None,
            }
        });
        let (place, grouped) = own.ok_or_else(|| {
            ControlError::invalid_input("Only a terminal of its own goes back in its group.")
        })?;
        let group = (self.tabs.iter_mut().flat_map(|tab| &mut tab.panes))
            .find(|info| info.kind == PaneKind::TerminalGroup);
        let shown = if let Some(group) = group {
            let id = group.pane;
            group_shows(group, grouped);
            self.take(at, pane, false);
            id
        } else {
            group_shows(&mut self.tabs[at].panes[place], grouped);
            pane
        };
        self.placed(shown)
    }

    /// Brings back what the close `closed` took.
    fn reopen(&mut self, closed: u64) -> Result<PanePlace, ControlError> {
        let at = (self.kept.iter()).position(|(number, _)| *number == closed);
        let at = at.ok_or_else(|| ControlError::not_found(format!("No close {closed} is kept.")))?;
        let (_, tabs) = self.kept.remove(at);
        let back = (tabs.iter().flat_map(|tab| &tab.panes))
            .find(|info| !self.tabs.iter().any(|tab| tab.panes.contains(info)))
            .map(|info| info.pane);
        self.tabs = tabs;
        self.placed(back.unwrap_or(1))
    }

    /// Opens a tab of one pane showing the terminal `handle` before the others.
    fn open_first(&mut self, handle: &str) {
        let pane = self.next_pane;
        self.next_pane += 1;
        self.tabs.insert(0, own_tab(pane, handle, "zsh"));
        self.renumber();
    }

    /// Opens a tab, the last, of a chat beside the worktree's terminal group of three terminals.
    fn open_group(&mut self) {
        let (chat, group) = (self.next_pane, self.next_pane + 1);
        self.next_pane += 2;
        self.tabs.push(group_tab(chat, group));
        self.renumber();
    }

    /// Takes the terminal `handle` out of `pane`, the worktree's terminal group, into a tab of its
    /// own right after the group's, the Mac's window showing what it showed; the group's only
    /// terminal takes the group's pane for its own. Refused for a pane that isn't a group, or a
    /// terminal it doesn't hold.
    fn detach(&mut self, pane: u64, handle: &str) -> Result<PanePlace, ControlError> {
        let at = self.tab_of(pane)?;
        let group = (self.tabs[at].panes.iter_mut())
            .find(|info| info.pane == pane && info.kind == PaneKind::TerminalGroup)
            .ok_or_else(|| {
                ControlError::invalid_input(format!("Pane {pane} is no terminal group."))
            })?;
        let Some(gone) = group_leaves(group, handle)? else {
            return self.placed(pane);
        };
        let new = self.next_pane;
        self.next_pane += 1;
        self.tabs
            .insert(at + 1, own_tab(new, &gone.terminal, &gone.title));
        self.renumber();
        self.placed(new)
    }

    /// Moves the tab of `pane` to the place `to`.
    fn move_tab(&mut self, pane: u64, to: usize) -> Result<PanePlace, ControlError> {
        let at = self.tab_of(pane)?;
        let tab = self.tabs.remove(at);
        let to = to.min(self.tabs.len());
        self.tabs.insert(to, tab);
        self.renumber();
        self.placed(pane)
    }

    /// Each tab's index its place again.
    fn renumber(&mut self) {
        for (index, tab) in self.tabs.iter_mut().enumerate() {
            tab.index = index as u32;
        }
    }
}
