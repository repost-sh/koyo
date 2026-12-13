//! The window as it was, kept for the next one (`docs/browser.md`): each checkout's tabs in
//! their order, split as they were, with the tab shown and whether they're collapsed in the
//! sidebar, and the checkout selected in each project, in a file in the app's data folder.
//! What's kept follows from what the panes show: any change to the shared state (`Shared`),
//! whichever way a tab came, moved or went, has it written a moment later, and on the way out,
//! as the panes show it then. A window closed and opened again from the Dock reads it as a launch does. Each space's
//! loose pages, which are no checkout's, are in it too (`loose.rs`); the pinned pages are kept
//! beside it in a file of their own (`pinned.rs`).
//!
//! A checkout's tabs come back once git lists it, before the terminals the daemon keeps and the
//! chats the host does are looked for: those find their panes where they were, and bring back
//! in a tab of its own only what the window didn't know of (`terminals/restore.rs`,
//! `chat/tabs.rs`). Nothing of a tab is made until it's shown.

use std::path::{Path, PathBuf};
use std::time::Duration;

use gpui_kit::{App, Context, Entity, Global, WeakEntity};
use serde::{Deserialize, Serialize};

use super::Shared;
use crate::blocking::{self, Blocking};
use crate::kept_file::{self, KeptFile};
use crate::model::{Tab, Win, Workspace};
use crate::settings;

mod before;
mod loose;
mod pinned;
mod shape;
#[cfg(test)]
mod tests;
pub(super) mod torn;

pub use loose::KeptSpace;
pub use shape::{KeptPane, KeptTree};
pub use torn::{KeptFrame, KeptHeld, KeptTorn};

/// What the file is called, in the app's data folder.
const FILE: &str = "window.json";
/// How long after a change it's written, with whatever else changed meanwhile.
const SAVE_DELAY: Duration = Duration::from_millis(500);

/// A checkout's tabs.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct KeptCheckout {
    /// The main checkout of the project it's in, so its tabs go when the project does.
    pub project: PathBuf,
    pub checkout: PathBuf,
    /// The tab shown, by its place among `tabs`.
    #[serde(default)]
    pub shown: usize,
    /// Whether its tabs are collapsed under its row in the sidebar; left out while they aren't.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub collapsed: bool,
    /// In the order the tabs had, each a pane or a split of them.
    pub tabs: Vec<KeptTree>,
    /// The tabs each window torn off holds, and the one it shows (`torn.rs`); left out while
    /// the main window holds them all.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub held: Vec<KeptHeld>,
}

/// The checkout selected in a project, by its main checkout.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeptProject {
    pub project: PathBuf,
    pub checkout: PathBuf,
}

/// What the file holds.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Kept {
    #[serde(default)]
    pub projects: Vec<KeptProject>,
    #[serde(default)]
    pub checkouts: Vec<KeptCheckout>,
    /// Each space's loose pages, which are no checkout's (`loose.rs`); left out with none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub spaces: Vec<KeptSpace>,
    /// The windows torn off the main window (`torn.rs`); left out with none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub torn: Vec<KeptTorn>,
}

#[derive(Default)]
pub struct KeptWindow {
    /// Where it's kept, if the app has a folder to keep it in.
    file: KeptFile,
    /// The checkouts read from the file whose tabs aren't back yet: carried through every
    /// write until their checkout is listed, or their project is gone or listed without it.
    waiting: Vec<KeptCheckout>,
    /// The projects read from the file whose checkout isn't selected again yet: until git
    /// lists their worktrees.
    selecting: Vec<KeptProject>,
    /// The windows torn off read from the file that aren't open again yet: until git lists
    /// their project.
    torn: Vec<KeptTorn>,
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

    /// What the file in the app's data folder holds.
    pub fn read(may: Blocking<'_>) -> Self {
        Self::at(Self::path(), may)
    }

    /// What the file at `path` holds. With no such file yet, the browser tabs the build before
    /// kept beside it (`browser-tabs.json`) come back, each a tab of its own as they did then.
    pub(super) fn at(path: Option<PathBuf>, may: Blocking<'_>) -> Self {
        let kept = (path.as_deref())
            .map(|path| read_file(path, may))
            .unwrap_or_default();
        let pins = (path.as_deref()).map(|path| path.with_file_name(pinned::FILE));
        KeptWindow {
            file: KeptFile::new(path),
            waiting: kept.checkouts.clone(),
            selecting: kept.projects.clone(),
            torn: kept.torn.clone(),
            frames: Vec::new(),
            kept,
            pins: pinned::PinsFile::at(pins, may),
        }
    }

    /// The addresses of the pages it brings back: each checkout's, each space's loose ones, and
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
        for tab in self.kept.checkouts.iter().flat_map(|checkout| &checkout.tabs) {
            of_tree(tab, &mut addresses);
        }
        let loose = self.kept.spaces.iter().flat_map(|space| &space.tabs);
        addresses.extend(loose.map(|tab| tab.url.as_str()));
        addresses.extend(self.pins.addresses());
        addresses
    }

    /// Whether any checkout tab it brings back holds an Editor pane.
    pub fn has_editor(&self) -> bool {
        fn in_tree(tree: &KeptTree) -> bool {
            match tree {
                KeptTree::Split { first, second, .. } => in_tree(first) || in_tree(second),
                KeptTree::Pane(KeptPane::Editor) => true,
                KeptTree::Pane(_) => false,
            }
        }
        self.kept
            .checkouts
            .iter()
            .flat_map(|checkout| &checkout.tabs)
            .any(in_tree)
    }

    /// Drops what waits for a checkout that won't come: its project gone, or listed without it.
    fn retain_waiting(&mut self, workspace: &Workspace) {
        let project = |path: &Path| workspace.projects.iter().find(|held| held.path == path);
        self.waiting.retain(|waiting| {
            project(&waiting.project).is_some_and(|project| {
                project.branches.is_empty()
                    || (project.branches.iter()).any(|unit| unit.worktree.path == waiting.checkout)
            })
        });
        (self.selecting).retain(|selecting| project(&selecting.project).is_some());
        (self.torn).retain(|torn| project(&torn.project).is_some());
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
        KeptWindow::at(at, may)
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

/// What's in the file, or nothing if it can't be read: tabs aren't worth stopping for. The
/// first time there's none, what the browser tabs' own file held.
fn read_file(path: &Path, may: Blocking<'_>) -> Kept {
    if !path.exists() {
        return Kept {
            checkouts: before::tabs_kept_before(path, may),
            ..Kept::default()
        };
    }
    kept_file::read(path, may).unwrap_or_default()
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

    /// Where to write the main window as it is now, and its JSON, if a write is due, which then
    /// no longer is, and the window isn't what the file holds already.
    fn window_due(&mut self, cx: &App) -> Option<(PathBuf, Vec<u8>)> {
        let path = self.kept.file.take_due()?;
        self.kept.retain_waiting(&self.workspace);
        let now = self.window_now(cx);
        if now == self.kept.kept {
            return None;
        }
        self.kept.kept = now;
        Some((path, kept_file::encode(&self.kept.kept)?))
    }

    /// What's kept of the windows: each listed project's checkout selected in the main window,
    /// and each listed checkout's tabs, as the panes show them, with the windows torn off holding
    /// any; then what still waits for its checkout or its project's list.
    fn window_now(&self, cx: &App) -> Kept {
        let by = Win::Main;
        let mut now = Kept::default();
        for project in &self.workspace.projects {
            if let Some(unit) = project.branch(by) {
                now.projects.push(KeptProject {
                    project: project.path.clone(),
                    checkout: unit.worktree.path.clone(),
                });
            } else {
                let waiting = self.kept.selecting.iter();
                now.projects
                    .extend(waiting.filter(|kept| kept.project == project.path).cloned());
            }
            for unit in &project.branches {
                let Some(shown) = unit.shown(by) else {
                    continue;
                };
                let kept = kept_with_places(unit.tabs(), |tab: &Tab| self.kept_tree(tab, cx));
                if !kept.is_empty() {
                    now.checkouts.push(KeptCheckout {
                        project: project.path.clone(),
                        checkout: unit.worktree.path.clone(),
                        shown: place_of(&kept, shown),
                        collapsed: unit.is_collapsed(),
                        held: self.kept_held(unit, &kept),
                        tabs: kept.into_iter().map(|(_, tab)| tab).collect(),
                    });
                }
            }
        }
        let (torn, waiting) = self.kept_torn();
        now.checkouts.extend(waiting);
        now.torn = torn;
        now.spaces = self.kept_spaces(cx);
        now
    }

    /// Brings the window back as the file has it, for the projects and checkouts git lists
    /// now, once a window: each project on the checkout it had selected, and each checkout's
    /// tabs in the order they had, split as they were, the one shown shown, collapsed in the
    /// sidebar if they were. Tabs opened on a checkout meanwhile come after them and stay
    /// shown, collapsed or not as they are. No pane's content is made until its
    /// tab is shown; a pane whose content is gone isn't brought back, and its split keeps the
    /// other side.
    pub(crate) fn restore_window(&mut self, cx: &mut Context<Self>) {
        let selecting = std::mem::take(&mut self.kept.selecting);
        for kept in selecting {
            let Some(at) = self.workspace.project_index(&kept.project) else {
                continue;
            };
            let project = &mut self.workspace.projects[at];
            if project.branches.is_empty() {
                self.kept.selecting.push(kept);
                continue;
            }
            let selected =
                (project.branches.iter()).position(|unit| unit.worktree.path == kept.checkout);
            if let Some(branch) = selected {
                project.select_branch(Win::Main, branch);
            }
        }
        let waiting = std::mem::take(&mut self.kept.waiting);
        let (listed, waiting): (Vec<_>, Vec<_>) = (waiting.into_iter())
            .partition(|kept| self.workspace.unit_at(&kept.checkout).is_some());
        self.kept.waiting = waiting;
        let back: Vec<_> = (listed.iter())
            .map(|kept| kept_with_places(&kept.tabs, |tree| self.tab_of_kept(tree, cx)))
            .collect();
        let places = (listed.iter().zip(&back))
            .map(|(kept, back)| (kept, back.iter().map(|(place, _)| *place).collect()))
            .collect::<Vec<_>>();
        let torn = self.torn_back(&places, cx);
        for (kept, back) in listed.iter().zip(back) {
            self.checkout_back(kept, back, &torn);
        }
    }

    /// Brings back the tabs of checkout `kept` that do, `back`, each with its place among those
    /// kept: each held by the window that held it, as the windows torn off opening again are
    /// now, `torn`, by their numbers in the file, and the main window's when its window isn't.
    fn checkout_back(&mut self, kept: &KeptCheckout, back: Vec<(usize, Tab)>, torn: &[(u64, Win)]) {
        let Some((project, branch)) = self.workspace.unit_at(&kept.checkout) else {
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

    /// From now on the window is kept at `path`, as if the app had just started.
    #[cfg(test)]
    pub(crate) fn keep_window_at(&mut self, path: &Path) {
        self.kept = blocking::in_test(|may| KeptWindow::at(Some(path.to_owned()), may));
    }
}
