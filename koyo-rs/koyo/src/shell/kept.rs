//! The window as it was, kept for the next one (`docs/browser.md`): each project as the window
//! last knew it, by its key, with the hosts that held it and its worktrees, by their ids, each
//! with its host, folder and head, its tabs in their order, split as they were, the tab shown and
//! whether they're collapsed in the sidebar, and the worktree selected in each project, in a
//! file in the app's data folder (`docs/hosts.md` 3.2). What's kept follows from what the panes
//! show: any change to the shell, whichever way a tab came, moved or went, has it written a
//! moment later, and on the way out, as the panes show it then. A window closed and opened again
//! from the Dock reads it as a launch does. Each space's loose pages, which are no checkout's,
//! are in it too (`loose.rs`); the pinned pages are kept beside it in a file of their own
//! (`pinned.rs`). What the builds before kept by host and path is carried over once, as the app
//! launches (`carry.rs`).
//!
//! The window comes back as the file has it before any host is heard from, so a project whose
//! hosts can't be reached shows its worktrees and their tabs as the window last knew them
//! (`docs/hosts.md` 6.1). The hosts' lists take it from there: a worktree its host no longer
//! lists goes, with its tabs, and so does a project once every host that held it was heard
//! without it (`workspace_service::Heard`). The terminals the daemon keeps and the chats the host
//! does find their panes where they were, and come back in a tab of their own only where the
//! window didn't know of them (`terminals/restore.rs`, `chat/tabs.rs`). Nothing of a tab is made
//! until it's shown.

use std::path::PathBuf;
use std::time::Duration;

use gpui_kit::{App, Context, Global, WeakEntity};
use koyo_workspace_control::Head;
use serde::{Deserialize, Serialize};

use super::Shell;
use crate::blocking::{self, Blocking};
use crate::kept_file::{self, KeptFile};
use crate::model::{BranchUnit, Project, Tab};
use crate::place::{HostId, Key, Seat, WorktreeId};
use crate::settings;
use crate::workspace_service::{self, wire};

pub mod carry;
mod loose;
mod pinned;
mod shape;
#[cfg(test)]
mod tests;

pub use loose::KeptSpace;
pub use shape::{KeptPane, KeptTree};

/// What the file is called, in the app's data folder.
const FILE: &str = "window.json";
/// How long after a change it's written, with whatever else changed meanwhile.
const SAVE_DELAY: Duration = Duration::from_millis(500);

/// A project as the window last knew it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct KeptProject {
    pub key: Key,
    pub name: String,
    /// The hosts that held it, each with its folder there.
    pub hosts: Vec<KeptHost>,
    /// The worktree selected, by its id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selected: Option<WorktreeId>,
    /// Its worktrees, in the order the sidebar listed them.
    #[serde(default)]
    pub worktrees: Vec<KeptWorktree>,
}

/// A host that held a project, and its folder there: its main checkout, or its repository
/// when that's bare.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeptHost {
    /// Left out for this machine.
    #[serde(default, skip_serializing_if = "HostId::is_this")]
    pub host: HostId,
    pub path: PathBuf,
}

/// A worktree as the window last knew it, and its tabs.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct KeptWorktree {
    pub id: WorktreeId,
    /// Left out for this machine.
    #[serde(default, skip_serializing_if = "HostId::is_this")]
    pub host: HostId,
    pub path: PathBuf,
    pub head: Head,
    /// Whether it's its project's main checkout there.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub main: bool,
    /// The tab shown, by its place among `tabs`.
    #[serde(default)]
    pub shown: usize,
    /// Whether its tabs are collapsed under its row in the sidebar; left out while they aren't.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub collapsed: bool,
    /// In the order the tabs had, each a pane or a split of them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tabs: Vec<KeptTree>,
}

/// What the file holds.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Kept {
    #[serde(default)]
    pub projects: Vec<KeptProject>,
    /// Each space's loose pages, which are no checkout's (`loose.rs`); left out with none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub spaces: Vec<KeptSpace>,
}

#[derive(Default)]
pub struct KeptWindow {
    /// Where it's kept, if the app has a folder to keep it in.
    file: KeptFile,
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

    /// What the file at `path` holds.
    pub(crate) fn at(path: Option<PathBuf>, may: Blocking<'_>) -> Self {
        let kept = (path.as_deref())
            .and_then(|path| kept_file::read(path, may))
            .unwrap_or_default();
        let pins = (path.as_deref()).map(|path| path.with_file_name(pinned::FILE));
        KeptWindow {
            file: KeptFile::new(path),
            kept,
            pins: pinned::PinsFile::at(pins, may),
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
}

impl KeptHost {
    fn seat(&self) -> Seat {
        Seat {
            host: self.host,
            path: self.path.clone(),
        }
    }
}

impl KeptWorktree {
    /// The worktree `unit` as it's kept, with `tabs`, the one at `shown` shown.
    fn of(unit: &BranchUnit, (tabs, shown): (Vec<KeptTree>, usize)) -> Self {
        KeptWorktree {
            id: unit.id.clone(),
            host: unit.host,
            path: unit.worktree.path.clone(),
            head: wire::wire_head(unit.worktree.head.clone()),
            main: unit.is_main(),
            shown,
            collapsed: unit.is_collapsed(),
            tabs,
        }
    }

    /// Its checkout, as git lists it.
    fn checkout(&self) -> koyo_git::Worktree {
        koyo_git::Worktree {
            path: self.path.clone(),
            head: wire::git_head(self.head.clone()),
            is_main: self.main,
        }
    }
}

/// The shell made last, whose window and pinned pages are written as the app quits.
struct Quitting(WeakEntity<Shell>);

impl Global for Quitting {}

impl Quitting {
    fn shell(cx: &App) -> Option<WeakEntity<Shell>> {
        Some(cx.try_global::<Self>()?.0.clone())
    }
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

/// Of `items`, what `keep` keeps of each, in order; and among those the place of the one at
/// `shown`, or of the last kept before it: the tab shown, or the one before it when it isn't
/// kept.
fn kept_and_shown<T, U>(
    items: &[T],
    shown: usize,
    mut keep: impl FnMut(&T) -> Option<U>,
) -> (Vec<U>, usize) {
    let (mut kept, mut at) = (Vec::new(), 0);
    for (place, item) in items.iter().enumerate() {
        if let Some(item) = keep(item) {
            if place <= shown {
                at = kept.len();
            }
            kept.push(item);
        }
    }
    (kept, at)
}

impl Shell {
    /// Has the window written a moment from now, after any change to the shell: as it is
    /// then, so a run of changes, a divider dragged or a row fading, is looked at once.
    pub(crate) fn keep_window(&mut self, cx: &mut Context<Self>) {
        self.keep_pinned(cx);
        if self.kept.file.changed() {
            let shell = cx.weak_entity();
            kept_file::write_later(cx, SAVE_DELAY, move |cx| {
                shell.update(cx, |shell, cx| shell.window_due(cx)).ok()?
            });
        }
    }

    /// Has the window and the pinned pages written as the app quits, and as the window
    /// closes, if a write of either is due then: handed to their files' writers as it closes,
    /// written with everything else waiting as the app quits. Asked once for the app, as the
    /// first shell is made, of the shell made last, the window's: a shell gone has handed
    /// what was due as it closed.
    pub(super) fn keep_on_the_way_out(cx: &mut Context<Self>) {
        if !cx.has_global::<Quitting>() {
            kept_file::write_on_quit(cx, |cx| {
                Quitting::shell(cx)?.update(cx, |shell, cx| shell.window_due(cx)).ok().flatten()
            });
            kept_file::write_on_quit(cx, |cx| {
                Quitting::shell(cx)?.update(cx, |shell, _| shell.pinned_due()).ok().flatten()
            });
        }
        let shell = cx.weak_entity();
        cx.set_global(Quitting(shell));
        cx.on_release(|shell, cx| {
            for due in shell.what_is_due(cx) {
                kept_file::write_due(due, cx);
            }
        })
        .detach();
    }

    /// What's due to be written of the window and the pinned pages, taken now, as the window
    /// closes.
    fn what_is_due(&mut self, cx: &App) -> [Option<(PathBuf, Vec<u8>)>; 2] {
        [self.window_due(cx), self.pinned_due()]
    }

    /// Where to write the window as it is now, and its JSON, if a write is due, which then no
    /// longer is, and the window isn't what the file holds already.
    fn window_due(&mut self, cx: &App) -> Option<(PathBuf, Vec<u8>)> {
        let path = self.kept.file.take_due()?;
        let now = self.window_now(cx);
        if now == self.kept.kept {
            return None;
        }
        self.kept.kept = now;
        Some((path, kept_file::encode(&self.kept.kept)?))
    }

    /// What's kept: each project as the window knows it, with each worktree's tabs as the panes
    /// show them, and each space's loose pages.
    fn window_now(&self, cx: &App) -> Kept {
        let projects = (self.workspace.projects.iter())
            .map(|project| KeptProject {
                key: project.key.clone(),
                name: project.name.to_string(),
                hosts: (project.parts())
                    .map(|part| KeptHost {
                        host: part.seat.host,
                        path: part.seat.path.clone(),
                    })
                    .collect(),
                selected: project.branch().map(|unit| unit.id.clone()),
                worktrees: (project.branches.iter())
                    .map(|unit| {
                        let kept = |tab: &Tab| self.kept_tree(tab, cx);
                        let tabs = (unit.shown())
                            .map(|shown| kept_and_shown(unit.tabs(), shown, kept))
                            .unwrap_or_default();
                        KeptWorktree::of(unit, tabs)
                    })
                    .collect(),
            })
            .collect();
        Kept {
            projects,
            spaces: self.kept_spaces(cx),
        }
    }

    /// Brings the window back as the file has it, once, as it opens: each project on the hosts
    /// that held it, with its worktrees, each with its tabs in the order they had, split as they
    /// were, the one shown shown, collapsed in the sidebar if they were, and the worktree it had
    /// selected selected. A project the window has already stays as it is. Each is kept while a
    /// host it was on isn't heard from yet (`workspace_service::Heard`). No pane's content is
    /// made until its tab is shown; a pane whose content is gone isn't brought back, and its
    /// split keeps the other side.
    pub(crate) fn restore_window(&mut self, cx: &mut Context<Self>) {
        for kept in self.kept.kept.projects.clone() {
            if self.workspace.project_index(&kept.key).is_some() {
                continue;
            }
            let mut hosts = kept.hosts.iter().map(KeptHost::seat);
            let Some(first) = hosts.next() else {
                continue;
            };
            let mut project = Project::new(kept.key.clone(), kept.name.clone(), first);
            for seat in hosts {
                project.hold(seat);
            }
            for worktree in &kept.worktrees {
                let back = |tree: &KeptTree| self.tab_of_kept(tree, worktree.host, cx);
                let (tabs, shown) = kept_and_shown(&worktree.tabs, worktree.shown, back);
                let mut unit = BranchUnit::new(worktree.id.clone(), worktree.host, worktree.checkout());
                unit.restore(tabs, shown, worktree.collapsed);
                project.branches.push(unit);
            }
            project.reselect(kept.selected.clone());
            let holders = (kept.hosts.iter().map(|held| held.host))
                .chain(kept.worktrees.iter().map(|worktree| worktree.host));
            workspace_service::kept((&kept.key, &kept.name), holders, cx);
            self.workspace.projects.push(project);
        }
    }
}
