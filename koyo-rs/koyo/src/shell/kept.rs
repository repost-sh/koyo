//! The window as it was, kept for the next one (`docs/browser.md`): each project as the window
//! last knew it, by its key, with the hosts that held it and its worktrees, by their ids, each
//! with its host, folder and head, its tabs in their order, split as they were, the tab shown and
//! whether they're collapsed in the sidebar, and the worktree selected in each project, in a
//! file in the app's data folder (`docs/hosts.md` 3.2). The windows torn off the main window are
//! kept with it, each where it was on screen, and on each worktree the tabs each holds
//! (`torn.rs`). What's kept follows from what the panes show: any change to the shared state
//! (`Shared`), whichever way a tab came, moved or went, has it written a moment later, and on
//! the way out, as the panes show it then. A window closed and opened again from the Dock reads
//! it as a launch does. Each space's loose pages, which are no checkout's, are in it too
//! (`loose.rs`); the pinned pages are kept beside it in a file of their own (`pinned.rs`). What
//! the builds before kept by host and path is carried over once, as the app launches
//! (`carry.rs`).
//!
//! The window comes back as the file has it before any host is heard from, so a project whose
//! hosts can't be reached shows its worktrees and their tabs as the window last knew them
//! (`docs/hosts.md` 6.1). The hosts' lists take it from there: a worktree its host no longer
//! lists goes, with its tabs, and so does a project once every host that held it was heard
//! without it; a host that left the pool, as one removed from it, takes its worktrees with it. The terminals the daemon keeps and the chats the host
//! does find their panes where they were, and come back in a tab of their own only where the
//! window didn't know of them (`terminals/restore.rs`, `chat/tabs.rs`). Nothing of a tab is made
//! until it's shown.

use std::path::PathBuf;
use std::time::Duration;

use gpui_kit::{App, Context, Entity, Global, WeakEntity};
use koyo_workspace_control::Head;
use serde::{Deserialize, Serialize};

use super::Shared;
use crate::blocking::{self, Blocking};
use crate::kept_file::{self, KeptFile};
use crate::model::{BranchUnit, Project, Tab, Win};
use crate::place::before::Naming;
use crate::place::{Key, Seat, WorktreeId};
use crate::settings;
use crate::workspace_service::wire;

mod carry;
mod loose;
mod pinned;
mod shape;
#[cfg(test)]
mod tests;
pub(super) mod torn;

pub use loose::KeptSpace;
pub use shape::{KeptPane, KeptTree};
pub use torn::{KeptFrame, KeptHeld, KeptPages, KeptTorn};

/// What the file is called, in the app's data folder.
const FILE: &str = "window.json";
/// How long after a change it's written, with whatever else changed meanwhile.
const SAVE_DELAY: Duration = Duration::from_millis(500);

/// A project as the window last knew it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct KeptProject {
    pub key: Key,
    pub name: String,
    /// The hosts that held it, each with its folder there: its main checkout, or its repository
    /// when that's bare.
    pub hosts: Vec<Seat>,
    /// The worktree selected in the main window, by its id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selected: Option<WorktreeId>,
    /// Its worktrees, in the order the sidebar listed them.
    #[serde(default)]
    pub worktrees: Vec<KeptWorktree>,
}

/// A worktree as the window last knew it, and its tabs.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct KeptWorktree {
    pub id: WorktreeId,
    /// Where it was.
    #[serde(flatten)]
    pub seat: Seat,
    pub head: Head,
    /// Whether it's its project's main checkout there.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub main: bool,
    /// The tab the main window shows, by its place among `tabs`.
    #[serde(default)]
    pub shown: usize,
    /// Whether its tabs are collapsed under its row in the sidebar; left out while they aren't.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub collapsed: bool,
    /// In the order the tabs had, each a pane or a split of them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tabs: Vec<KeptTree>,
    /// The tabs each window torn off holds, and the one it shows (`torn.rs`); left out while
    /// the main window holds them all.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub held: Vec<KeptHeld>,
}

/// What the file holds. Its projects are always written, so a file without them is one the builds
/// before wrote (`carry.rs`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Kept {
    pub projects: Vec<KeptProject>,
    /// Each space's loose pages, which are no checkout's (`loose.rs`); left out with none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub spaces: Vec<KeptSpace>,
    /// The windows torn off the main window (`torn.rs`); left out with none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub torn: Vec<KeptTorn>,
    /// The windows torn off that list no project, holding loose pages alone (`torn.rs`); left out
    /// with none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub page_windows: Vec<KeptPages>,
}

#[derive(Default)]
pub struct KeptWindow {
    /// Where it's kept, if the app has a folder to keep it in.
    file: KeptFile,
    /// Where each window torn off is, by its number, as it last moved.
    frames: Vec<(u64, KeptFrame)>,
    /// What the file holds, or will once the write due is done.
    kept: Kept,
    /// The pinned pages' file, beside the window's (`pinned.rs`).
    pins: pinned::PinsFile,
}

impl KeptWindow {
    /// Where the window is kept: in the app's data folder; a test keeps it nowhere, and a
    /// test's or a visual check's window starts from [`KeptWindow::default`], which keeps none.
    pub fn path() -> Option<PathBuf> {
        settings::data_dir()
            .filter(|_| !cfg!(test))
            .map(|data| data.join(FILE))
    }

    /// What the file in the app's data folder holds, carried over with what `naming` names if
    /// it's kept as the builds before kept it.
    pub fn read(naming: &Naming<'_>, may: Blocking<'_>) -> Self {
        Self::at(Self::path(), naming, may)
    }

    /// What the file at `path` holds, and the pinned pages' file beside it, each carried over
    /// first with what `naming` names if it's kept as the builds before kept it (`carry.rs`).
    pub(crate) fn at(path: Option<PathBuf>, naming: &Naming<'_>, may: Blocking<'_>) -> Self {
        let kept = (path.as_deref())
            .and_then(|path| carry::read(path, naming, may))
            .unwrap_or_default();
        let pins = (path.as_deref()).map(|path| path.with_file_name(pinned::FILE));
        KeptWindow {
            file: KeptFile::new(path),
            frames: Vec::new(),
            kept,
            pins: pinned::PinsFile::at(pins, naming, may),
        }
    }

    /// The addresses of the pages it brings back: each worktree's, each space's loose ones, and
    /// the pinned ones.
    pub fn addresses(&self) -> Vec<&str> {
        fn of_tree<'a>(tree: &'a KeptTree, addresses: &mut Vec<&'a str>) {
            match tree {
                KeptTree::Split { first, second, .. } => {
                    of_tree(first, addresses);
                    of_tree(second, addresses);
                }
                KeptTree::Pane(KeptPane::Page { url, .. }) => addresses.push(url),
                KeptTree::Pane(_) => {}
            }
        }
        let mut addresses = Vec::new();
        let worktrees = self.kept.projects.iter().flat_map(|project| &project.worktrees);
        for tab in worktrees.flat_map(|worktree| &worktree.tabs) {
            of_tree(tab, &mut addresses);
        }
        let loose = self.kept.spaces.iter().flat_map(|space| &space.tabs);
        addresses.extend(loose.map(|tab| tab.url.as_str()));
        addresses.extend(self.pins.addresses());
        addresses
    }

    /// Whether any worktree's tab it brings back holds an Editor pane.
    pub fn has_editor(&self) -> bool {
        fn in_tree(tree: &KeptTree) -> bool {
            match tree {
                KeptTree::Split { first, second, .. } => in_tree(first) || in_tree(second),
                KeptTree::Pane(KeptPane::Editor) => true,
                KeptTree::Pane(_) => false,
            }
        }
        let worktrees = self.kept.projects.iter().flat_map(|project| &project.worktrees);
        worktrees.flat_map(|worktree| &worktree.tabs).any(in_tree)
    }
}

impl KeptWorktree {
    /// The worktree `unit` as it's kept, with `kept`, the tabs kept each with its place on it,
    /// those the windows torn off hold as `held` says.
    fn of(unit: &BranchUnit, kept: Vec<(usize, KeptTree)>, held: Vec<KeptHeld>) -> Self {
        KeptWorktree {
            id: unit.id.clone(),
            seat: unit.seat(),
            head: wire::wire_head(unit.worktree.head.clone()),
            main: unit.is_main(),
            shown: (unit.shown(Win::Main)).map_or(0, |shown| place_of(&kept, shown)),
            collapsed: unit.is_collapsed(),
            tabs: kept.into_iter().map(|(_, tab)| tab).collect(),
            held,
        }
    }

    /// Its checkout, as git lists it.
    fn checkout(&self) -> koyo_git::Worktree {
        koyo_git::Worktree {
            path: self.seat.path.clone(),
            head: wire::git_head(self.head.clone()),
            is_main: self.main,
        }
    }
}

/// The shared state made last, whose window and pinned pages are written as the app quits.
struct Quitting(WeakEntity<Shared>);

impl Global for Quitting {}

impl Quitting {
    fn shared(cx: &App) -> Option<WeakEntity<Shared>> {
        Some(cx.try_global::<Self>()?.0.clone())
    }
}

/// The app's shared state, while a window drawing it is open: the main window, or one torn off
/// it while the main window's closed, which the main window opens again onto.
pub fn live_shared(cx: &App) -> Option<Entity<Shared>> {
    Quitting::shared(cx)?.upgrade()
}

/// Told how opening the window again went.
type Opened = Box<dyn FnOnce(&gpui_kit::Result<()>, &mut App)>;

/// The window opening again, its files still being read: who's told once it's open.
#[derive(Default)]
struct Reopening(Vec<Opened>);

impl Global for Reopening {}

/// Opens the window again with what the file at `at` holds, read as a launch reads it but off
/// the main thread, once the writes due as the last window closed have landed: `open` opens it
/// when the read lands, and `opened` hears how that went. Asked again meanwhile, no second
/// window opens: that `opened` hears how the first went.
pub fn reopen(
    at: Option<PathBuf>,
    open: impl FnOnce(KeptWindow, &mut App) -> gpui_kit::Result<()> + 'static,
    opened: impl FnOnce(&gpui_kit::Result<()>, &mut App) + 'static,
    cx: &mut App,
) {
    let reopening = &mut cx.default_global::<Reopening>().0;
    reopening.push(Box::new(opened));
    if reopening.len() > 1 {
        return;
    }
    let writers = kept_file::Writers::of(cx);
    let read = blocking::spawn(cx.background_executor(), move |may| {
        writers.settle(may);
        KeptWindow::at(at, &Naming::default(), may)
    });
    cx.spawn(async move |cx| {
        let kept = read.await;
        cx.update(|cx| {
            let result = open(kept, cx);
            for opened in std::mem::take(&mut cx.global_mut::<Reopening>().0) {
                opened(&result, cx);
            }
        });
    })
    .detach();
}

/// Of `items`, what `keep` keeps of each, in order, each with the place its item had.
fn kept_with_places<T, U>(items: &[T], keep: impl FnMut(&T) -> Option<U>) -> Vec<(usize, U)> {
    let mut keep = keep;
    (items.iter().enumerate())
        .filter_map(|(place, item)| Some((place, keep(item)?)))
        .collect()
}

/// Among `kept`, each with the place its item had, the place of the one whose item was at `at`,
/// or of the last kept before it: the tab shown, or the one before it when it isn't kept.
fn place_of<U>(kept: &[(usize, U)], at: usize) -> usize {
    (kept.iter()).rposition(|(was, _)| *was <= at).unwrap_or(0)
}

impl Shared {
    /// Has the window written a moment from now, after any change to the shared state: as it
    /// is then, so a run of changes, a divider dragged or a row fading, is looked at once.
    pub(crate) fn keep_window(&mut self, cx: &mut Context<Self>) {
        self.keep_pinned(cx);
        if self.kept.file.changed() {
            let shared = cx.weak_entity();
            kept_file::write_later(cx, SAVE_DELAY, move |cx| {
                shared.update(cx, |shared, cx| shared.window_due(cx)).ok()?
            });
        }
    }

    /// Has the window and the pinned pages written as the app quits, and as the shared state
    /// goes with the main window closing, if a write of either is due then: handed to their
    /// files' writers as it goes, written with everything else waiting as the app quits. Asked
    /// once for the app, as the first shared state is made, of the one made last, the
    /// window's: one gone has handed what was due as it went.
    pub(super) fn keep_on_the_way_out(cx: &mut Context<Self>) {
        if !cx.has_global::<Quitting>() {
            kept_file::write_on_quit(cx, |cx| {
                Quitting::shared(cx)?
                    .update(cx, |shared, cx| shared.window_due(cx))
                    .ok()
                    .flatten()
            });
            kept_file::write_on_quit(cx, |cx| {
                Quitting::shared(cx)?
                    .update(cx, |shared, _| shared.pinned_due())
                    .ok()
                    .flatten()
            });
        }
        let shared = cx.weak_entity();
        cx.set_global(Quitting(shared));
        cx.on_release(|shared, cx| {
            for due in shared.what_is_due(cx) {
                kept_file::write_due(due, cx);
            }
        })
        .detach();
    }

    /// What's due to be written of the window and the pinned pages, taken now, as the shared
    /// state goes with the main window.
    fn what_is_due(&mut self, cx: &App) -> [Option<(PathBuf, Vec<u8>)>; 2] {
        [self.window_due(cx), self.pinned_due()]
    }

    /// Where to write the windows as they are now, and their JSON, if a write is due, which then
    /// no longer is, and the windows aren't what the file holds already.
    fn window_due(&mut self, cx: &App) -> Option<(PathBuf, Vec<u8>)> {
        let path = self.kept.file.take_due()?;
        let now = self.window_now(cx);
        if now == self.kept.kept {
            return None;
        }
        self.kept.kept = now;
        Some((path, kept_file::encode(&self.kept.kept)?))
    }

    /// What's kept of the windows: each project as the main window knows it, with each
    /// worktree's tabs as the panes show them and the windows torn off holding any, each space's
    /// loose pages, and the windows torn off.
    fn window_now(&self, cx: &App) -> Kept {
        let projects = (self.workspace.projects.iter())
            .map(|project| KeptProject {
                key: project.key.clone(),
                name: project.name.to_string(),
                hosts: project.parts().map(|part| part.seat.clone()).collect(),
                selected: project.branch(Win::Main).map(|unit| unit.id.clone()),
                worktrees: (project.branches.iter())
                    .map(|unit| {
                        let kept =
                            kept_with_places(unit.tabs(), |tab: &Tab| self.kept_tree(tab, cx));
                        let held = self.kept_held(unit, &kept);
                        KeptWorktree::of(unit, kept, held)
                    })
                    .collect(),
            })
            .collect();
        Kept {
            projects,
            spaces: self.kept_spaces(cx),
            torn: self.kept_torn(),
            page_windows: self.kept_page_windows(),
        }
    }

    /// Brings the windows back as the file has them, once, as the main window opens: each
    /// project on the hosts that held it, with its worktrees, each with its tabs in the order
    /// they had, split as they were, the one shown shown, collapsed in the sidebar if they were,
    /// and the worktree it had selected selected; and each window torn off that still holds
    /// something, where it was, with the tabs it held. A project the window has already stays as
    /// it is. Each is held by the hosts it was on until each lists its projects without it. No
    /// pane's content is made until its tab is shown; a pane whose content is gone isn't brought
    /// back, and its split keeps the other side.
    pub(crate) fn restore_window(&mut self, cx: &mut Context<Self>) {
        let kept = self.kept.kept.clone();
        let mut back = Vec::new();
        for kept in &kept.projects {
            if self.workspace.project_index(&kept.key).is_some() {
                continue;
            }
            let mut hosts = kept.hosts.iter().cloned();
            let Some(first) = hosts.next() else {
                continue;
            };
            let mut project = Project::new(kept.key.clone(), kept.name.clone(), first);
            for seat in hosts {
                project.hold(seat);
            }
            for worktree in &kept.worktrees {
                let host = worktree.seat.host;
                let tabs =
                    kept_with_places(&worktree.tabs, |tree| self.tab_of_kept(tree, host, cx));
                let unit = BranchUnit::new(worktree.id.clone(), host, worktree.checkout());
                project.branches.push(unit);
                back.push((worktree, tabs));
            }
            let selected =
                (project.branches.iter()).position(|unit| kept.selected.as_ref() == Some(&unit.id));
            if let Some(branch) = selected {
                project.select_branch(Win::Main, branch);
            }
            self.workspace.projects.push(project);
        }
        let places: Vec<_> = (back.iter())
            .map(|(kept, tabs)| (*kept, tabs.iter().map(|(place, _)| *place).collect()))
            .collect();
        let torn = self.torn_back(kept.torn, &places, cx);
        for (kept, tabs) in back {
            self.worktree_back(kept, tabs, &torn);
        }
        self.tell_projects(cx);
    }

    /// Brings back the tabs of worktree `kept` that do, `back`, each with its place among those
    /// kept: each held by the window that held it, as the windows torn off opening again are
    /// now, `torn`, by their numbers in the file, and the main window's when its window isn't.
    fn worktree_back(&mut self, kept: &KeptWorktree, back: Vec<(usize, Tab)>, torn: &[(u64, Win)]) {
        let Some((project, branch)) = self.workspace.unit_of(&kept.id) else {
            return;
        };
        let now = |window: u64| {
            torn.iter()
                .find(|(was, _)| *was == window)
                .map(|(_, by)| *by)
        };
        let holder = |place: usize| {
            let held = kept.held.iter().find(|held| held.tabs.contains(&place));
            held.and_then(|held| now(held.window)).unwrap_or(Win::Main)
        };
        let shown = place_of(&back, kept.shown);
        let unit = &mut self.workspace.projects[project].branches[branch];
        let shown_by: Vec<(Win, usize)> = (kept.held.iter())
            .filter_map(|held| Some((now(held.window)?, place_of(&back, held.shown))))
            .collect();
        let tabs = back
            .into_iter()
            .map(|(place, tab)| (tab, holder(place)))
            .collect();
        unit.restore(tabs, shown, kept.collapsed);
        for (by, at) in shown_by {
            unit.show(by, at);
        }
    }
}
