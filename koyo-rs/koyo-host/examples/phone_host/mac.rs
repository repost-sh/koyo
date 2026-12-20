//! The Mac's app of a host of the phone's tests, which `tests/phone` starts too: the app's
//! stand-in (`koyo_app_api::stand_in`) on the host's control folder, where the host's gateway
//! passes the phone's calls, holding the layout of one worktree, two tabs, the first split
//! between a terminal and a chat at work, the second a terminal, which the phone's pane
//! operations change as the Mac's would: a split puts the new pane beside the one split, a close
//! takes a pane or a tab out and keeps it to bring back, a move reorders the tabs; and which the
//! person at the Mac changes too, splitting a pane or showing a terminal in a tab of its own.
//! Every change is sent to the layout's followers, as the Mac sends one. It says what new branches go under,
//! `me`, and a theme of its own in each appearance; it lists the projects and
//! the spaces it's told to (`MacApp::lists`), and none before; and it tells its caller each call
//! it answered, a follow's reads among them, with who made it.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex, PoisonError, Weak};
use std::time::Duration;

use koyo_app_api::ops::project::{ProjectList, ProjectListOutput, SpaceInfo};
use koyo_app_api::ops::settings::{
    AddressBar, Appearance, BranchPrefix, Devtools, DevtoolsDock, LoosePages, SettingsGet,
    SettingsValues, Tabs,
};
use koyo_app_api::ops::shared::{
    Axis, Edge, Head, PaneInfo, PaneKind, PanePlace, PaneTree, ProjectInfo, ProjectKey, WorktreeInfo,
};
use koyo_app_api::ops::tab::{TabInfo, TabList, TabListOutput, WorktreeTabs};
use koyo_app_api::rpc::{FollowLook, control_folder};
use koyo_app_api::stand_in::{Answer, Call, StandIn};
use koyo_app_api::{ControlError, Details, ErrorCode, Scope};
use koyo_workspace_control::{Key, WorktreeId};
use serde_json::{Value, json};

use crate::host::Failed;
use crate::look::Themes;


/// The title of the chat at work in the first tab, which a close stops.
pub const AT_WORK: &str = "Fix the login";

/// The Mac's app, serving until it's dropped.
pub struct MacApp {
    app: Arc<StandIn>,
    layout: Arc<Mutex<Panes>>,
    answered: Receiver<Call>,
}

/// The worktree's tabs, and what a close keeps to bring back.
struct Panes {
    worktree: PathBuf,
    tabs: Vec<TabInfo>,
    next_pane: u64,
    next_close: u64,
    /// Each close kept, by the number `tab_reopen` takes: the tabs as they were before it.
    kept: Vec<(u64, Vec<TabInfo>)>,
    /// The projects and the spaces the Mac lists, once it's told them.
    sidebar: Option<ProjectListOutput>,
    /// The themes the Mac draws in, its own until it's told others.
    themes: Themes,
}

impl MacApp {
    /// The app of the data folder `data`, holding the layout of the worktree at `worktree`.
    pub fn start(data: &Path, worktree: &Path) -> Result<MacApp, Failed> {
        let layout = Arc::new(Mutex::new(Panes::of(worktree)));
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
        let app = Arc::new(StandIn::start(&control_folder(data), Scope::DEVICE.to_vec(), answer)?);
        let pushing: Weak<StandIn> = Arc::downgrade(&app);
        std::thread::Builder::new()
            .name("mac-app-push".into())
            .spawn(move || {
                while nudged.recv().is_ok() {
                    let Some(app) = pushing.upgrade() else {
                        return;
                    };
                    app.push::<TabList>();
                    app.push::<SettingsGet>();
                    app.push::<FollowLook>();
                }
            })?;
        Ok(MacApp {
            app,
            layout,
            answered,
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
}

impl Panes {
    /// The layout of the worktree at `worktree` as the app starts.
    fn of(worktree: &Path) -> Panes {
        let pane = |pane, kind, title: &str, terminal: Option<&str>, chat: Option<&str>| PaneInfo {
            pane,
            kind,
            title: title.to_owned(),
            url: None,
            file: None,
            terminal: terminal.map(str::to_owned),
            chat: chat.map(str::to_owned),
            focused: pane == 1,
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
            tabs: vec![split, alone],
            next_pane: 4,
            next_close: 1,
            kept: Vec::new(),
            sidebar: None,
            themes: Themes::new(),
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
            "look" => (serde_json::to_value(self.themes.look), false),
            "project_list" => {
                let listed = self.sidebar.as_ref().ok_or_else(|| {
                    ControlError::internal("the Mac's stand-in lists no projects yet")
                })?;
                (serde_json::to_value(listed), false)
            }
            "pane_split" => {
                let edge = serde_json::from_value(input["edge"].clone())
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
            other => {
                let unasked = format!("the Mac's stand-in answers no {other}");
                return Err(ControlError::internal(unasked));
            }
        };
        let said = said.map_err(|error| ControlError::internal(error.to_string()))?;
        Ok((said, changes))
    }

    fn listed(&self) -> TabListOutput {
        TabListOutput {
            worktrees: vec![WorktreeTabs {
                path: self.worktree.display().to_string(),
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
            pane: new,
            kind,
            title: chat.map_or("zsh", |_| "New chat").to_owned(),
            url: None,
            file: None,
            terminal: terminal.map(str::to_owned),
            chat: chat.map(str::to_owned),
            focused: false,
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
        let only = self.tabs[at].panes.len() == 1;
        if tab || only {
            self.tabs.remove(at);
        } else {
            let open = &mut self.tabs[at];
            open.layout = without(open.layout.clone(), pane).unwrap_or(PaneTree::Pane { pane });
            open.panes.retain(|info| info.pane != pane);
        }
        self.renumber();
        Ok(number)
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
        let tab = TabInfo {
            index: 0,
            selected: false,
            layout: PaneTree::Pane { pane },
            panes: vec![PaneInfo {
                pane,
                kind: PaneKind::Terminal,
                title: "zsh".to_owned(),
                url: None,
                file: None,
                terminal: Some(handle.to_owned()),
                chat: None,
                focused: false,
            }],
            current: pane,
        };
        self.tabs.insert(0, tab);
        self.renumber();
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

/// `tree` with `pane` split, `new` at its `edge`, each side half.
fn beside(tree: PaneTree, pane: u64, new: u64, edge: Edge) -> PaneTree {
    match tree {
        PaneTree::Pane { pane: at } if at == pane => {
            let (axis, new_first) = match edge {
                Edge::Left => (Axis::Row, true),
                Edge::Right => (Axis::Row, false),
                Edge::Top => (Axis::Column, true),
                Edge::Bottom => (Axis::Column, false),
            };
            let (old, new) = (Box::new(tree), Box::new(PaneTree::Pane { pane: new }));
            let (first, second) = if new_first { (new, old) } else { (old, new) };
            PaneTree::Split {
                axis,
                ratio: 0.5,
                first,
                second,
            }
        }
        PaneTree::Split {
            axis,
            ratio,
            first,
            second,
        } => PaneTree::Split {
            axis,
            ratio,
            first: Box::new(beside(*first, pane, new, edge)),
            second: Box::new(beside(*second, pane, new, edge)),
        },
        other @ PaneTree::Pane { .. } => other,
    }
}

/// `tree` without `pane`, the other side of its split in the split's place; none when `tree` is
/// that pane alone.
fn without(tree: PaneTree, pane: u64) -> Option<PaneTree> {
    match tree {
        PaneTree::Pane { pane: at } if at == pane => None,
        PaneTree::Split {
            axis,
            ratio,
            first,
            second,
        } => match (without(*first, pane), without(*second, pane)) {
            (Some(first), Some(second)) => Some(PaneTree::Split {
                axis,
                ratio,
                first: Box::new(first),
                second: Box::new(second),
            }),
            (Some(left), None) | (None, Some(left)) => Some(left),
            (None, None) => None,
        },
        other @ PaneTree::Pane { .. } => Some(other),
    }
}

/// The Mac's settings: new branches under `me`.
fn settings(themes: &Themes) -> SettingsValues {
    SettingsValues {
        appearance: Appearance::System,
        tabs: Tabs::TopRail,
        address_bar: AddressBar::Page,
        loose_pages: LoosePages::PerSpace,
        sidebar_open_on_launch: true,
        worktrees_dir: None,
        branch_prefix: BranchPrefix::Custom("me".to_owned()),
        sidebar_width: 260.0,
        devtools: Devtools {
            dock: DevtoolsDock::Bottom,
            height: 300.0,
            width: 400.0,
        },
        dark_theme: themes.dark.clone(),
        light_theme: themes.light.clone(),
    }
}

/// What the Mac lists (`MacApp::lists`): `project`, known by `key`, with its main checkout `worktree`,
/// in the first of two spaces, the one shown; the second has none.
pub fn sidebar(project: &Path, worktree: &WorktreeId, key: &Key) -> ProjectListOutput {
    let key = match key.clone() {
        Key::Remote { remote } => ProjectKey::Remote { remote },
        Key::Minted { id } => ProjectKey::Minted { id },
    };
    let space = |id, name: &str, projects| SpaceInfo {
        id,
        name: name.to_owned(),
        projects,
    };
    ProjectListOutput {
        projects: vec![ProjectInfo {
            path: project.display().to_string(),
            name: "koyo".to_owned(),
            selected: true,
            error: None,
            worktrees: vec![WorktreeInfo {
                id: worktree.0.clone(),
                path: project.display().to_string(),
                head: Head::Branch("main".to_owned()),
                main: true,
                selected: true,
                tabs: 2,
                terminals: 2,
            }],
            key: key.clone(),
        }],
        spaces: vec![space(1, "Work", vec![key]), space(2, "Side", Vec::new())],
        shown_space: 1,
    }
}
