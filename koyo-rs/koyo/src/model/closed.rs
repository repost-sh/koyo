//! Tabs closed lately, and panes closed out of a checkout's split, to bring back with ⌘⇧T, the
//! newest first, or by the number each close was kept by: each where it was, a tab on its
//! checkout at its place, among its space's loose pages at theirs, or the pinned page it stays,
//! its panes split as they were, each holding what it showed (`Content::let_go`); a pane back in
//! its split.

use gpui_kit::App;

use super::{Pane, PaneKind, Spot, Tab, Taken, Workspace};
use crate::place::{Key, WorktreeId};

/// How many closes are kept.
pub const KEPT: usize = 25;

/// Where a closed tab was.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ClosedFrom {
    /// A worktree, by its id, which outlives its place in the list.
    Checkout(WorktreeId),
    /// The loose pages of the space known by `space`, its page of `project`'s profile, or of
    /// none's.
    Loose { space: u64, project: Option<Key> },
    /// The pinned pages: its tab stays there with no page, known by the page's pane.
    Pinned,
}

/// A tab as it was when it closed. Its panes' views are let go, so nothing of them runs on.
#[derive(Clone, Debug)]
pub struct ClosedTab {
    pub from: ClosedFrom,
    /// Where it was among the checkout's tabs, the space's loose pages, or the pinned ones.
    pub at: usize,
    pub tab: Tab,
}

/// A pane closed out of a checkout tab's split, as it was, its view let go: its checkout, by its
/// id, the place its tab was at, and where in the tab it was.
#[derive(Clone, Debug)]
pub struct ClosedPane {
    pub checkout: WorktreeId,
    pub at: usize,
    pub pane: Pane,
    pub taken: Taken,
}

/// A close kept to bring back.
#[derive(Clone, Debug)]
pub(super) enum Kept {
    Tab(ClosedTab),
    Pane(ClosedPane),
}

impl Kept {
    /// Where it was, as a tab's close says it.
    pub(super) fn from(&self) -> ClosedFrom {
        match self {
            Kept::Tab(closed) => closed.from.clone(),
            Kept::Pane(closed) => ClosedFrom::Checkout(closed.checkout.clone()),
        }
    }

    /// Its panes, left to right and top to bottom.
    pub(super) fn panes(&self) -> Vec<&Pane> {
        match self {
            Kept::Tab(closed) => closed.tab.panes(),
            Kept::Pane(closed) => vec![&closed.pane],
        }
    }
}

/// What comes back, and where it goes: a tab where `Spot` says, or a pane to its checkout, as
/// `(project, branch)`.
#[derive(Debug)]
pub enum Back {
    Tab(ClosedTab, Spot),
    Pane(ClosedPane, (usize, usize)),
}

impl Workspace {
    /// Keeps `closed` to bring back, letting the oldest go past [`KEPT`]: the number it's kept
    /// by. Its panes' views are let go: what a file had unsaved is gone with it, and a device's
    /// host ends.
    pub fn remember_closed(&mut self, mut closed: ClosedTab, cx: &App) -> u64 {
        for pane in closed.tab.panes_mut() {
            pane.content.let_go(cx);
        }
        self.keep(Kept::Tab(closed))
    }

    /// Keeps `closed` to bring back, as [`Workspace::remember_closed`] keeps a tab.
    pub fn remember_closed_pane(&mut self, mut closed: ClosedPane, cx: &App) -> u64 {
        closed.pane.content.let_go(cx);
        self.keep(Kept::Pane(closed))
    }

    fn keep(&mut self, kept: Kept) -> u64 {
        self.closes += 1;
        self.closed.push((self.closes, kept));
        if self.closed.len() > KEPT {
            self.closed.remove(0);
        }
        self.closes
    }

    /// Takes the tab closed last of those `which` takes, with where it goes back: a checkout's
    /// tab to its checkout, as `Spot::Checkout` at its place among the tabs there now, a
    /// loose page to its space's, and a pinned page's to its tile; or the pane closed last out
    /// of a checkout's split, to its checkout. Closes of checkouts gone since are let go, and
    /// pinned pages' unpinned or opened again since; those `which` leaves stay, to come back
    /// later.
    pub fn take_closed(&mut self, which: impl Fn(&ClosedFrom) -> bool) -> Option<Back> {
        while let Some(newest) = self.closed.iter().rposition(|(_, kept)| which(&kept.from())) {
            if let Some(back) = self.take_kept(newest) {
                return Some(back);
            }
        }
        None
    }

    /// Takes the close kept by `number`, with where it goes back, as [`Workspace::take_closed`]
    /// takes the newest: none when it's no longer kept, or has nowhere to go back to.
    pub fn take_closed_numbered(&mut self, number: u64) -> Option<Back> {
        let at = self.closed.iter().position(|(kept, _)| *kept == number)?;
        self.take_kept(at)
    }

    /// Takes the close kept at `at` among those kept, with where it goes back, if it may.
    fn take_kept(&mut self, at: usize) -> Option<Back> {
        let (_, kept) = self.closed.remove(at);
        let closed = match kept {
            Kept::Pane(closed) => {
                let unit = self.unit_of(&closed.checkout)?;
                return Some(Back::Pane(closed, unit));
            }
            Kept::Tab(closed) => closed,
        };
        let back = match &closed.from {
            ClosedFrom::Checkout(checkout) => self.unit_of(checkout).map(|(project, branch)| {
                let tabs = self.projects[project].branches[branch].tabs().len();
                Spot::Checkout(project, branch, closed.at.min(tabs))
            }),
            ClosedFrom::Loose { space, .. } => Some(Spot::Loose(*space, closed.tab.first().id)),
            ClosedFrom::Pinned => (self.pinned_of(closed.tab.first().id))
                .filter(|pinned| pinned.tab.first().view().is_none())
                .map(|_| Spot::Pinned),
        };
        back.map(|back| Back::Tab(closed, back))
    }

    /// Puts `tab` back as the pinned page its page's pane knows, and shows it, unless it's no
    /// longer pinned.
    pub fn restore_pinned(&mut self, tab: Tab) {
        let Some(at) = self.pinned_at(tab.first().id) else {
            return;
        };
        if let Some(closed) = self.pinned_tab_mut(at) {
            *closed = tab;
        }
        self.show_pinned(at);
    }

    /// Puts `tab` back at `at`, as `(project, branch, tab)`, held by the window holding its
    /// project, which shows it; says where it went back. A checkout has one Editor at most: one
    /// opened since stays, and the tab's goes, so a tab that held only its Editor shows the
    /// checkout's in its place.
    pub fn restore_tab(
        &mut self,
        (project, branch, at): (usize, usize, usize),
        mut tab: Tab,
    ) -> usize {
        let held = self.unit_holder(project, branch);
        let unit = &mut self.projects[project].branches[branch];
        let editor = |pane: &Pane| pane.kind() == PaneKind::Editor;
        let open = unit.tabs().iter().position(|tab| tab.any_pane(&editor));
        let theirs = (tab.panes().into_iter()).find(|pane| editor(pane)).map(|pane| pane.id);
        if let (Some(open), Some(theirs)) = (open, theirs)
            && tab.take(theirs).is_none()
        {
            self.select_tab(held, project, branch, open);
            return open;
        }
        let at = unit.insert(at, tab, held);
        self.select_tab(held, project, branch, at);
        at
    }

    /// Puts `pane`, closed out of a split of the tab that was at `at`, as `(project, branch,
    /// tab)`, back where `taken` says it was, and the window holding its tab shows it: in the
    /// tab that holds what took its room, else in a tab of its own after that one's place, held
    /// by the window holding its project. Says which tab it went back to. A checkout's Editor
    /// opened since stays, as [`Workspace::restore_tab`] keeps it; a terminal group joins the one
    /// opened since, whose tab is shown.
    pub fn restore_pane(
        &mut self,
        (project, branch, at): (usize, usize, usize),
        pane: Pane,
        taken: &Taken,
    ) -> usize {
        let held = self.unit_holder(project, branch);
        let unit = &mut self.projects[project].branches[branch];
        let editor = |pane: &Pane| pane.kind() == PaneKind::Editor;
        let open = unit.tabs().iter().position(|tab| tab.any_pane(&editor));
        if let Some(open) = open.filter(|_| editor(&pane)) {
            let by = unit.held(open).unwrap_or_default();
            self.select_tab(by, project, branch, open);
            return open;
        }
        let pane = match unit.join_group_pane(pane) {
            Ok(pane) => pane,
            Err(group) => {
                let by = unit.held(group).unwrap_or_default();
                self.select_tab(by, project, branch, group);
                return group;
            }
        };
        let holding = (unit.tabs().iter())
            .position(|tab| tab.any_pane(&|kept: &Pane| taken.was_beside(kept.id)));
        let left = match holding {
            Some(holding) => match unit.tabs_mut()[holding].put_back(pane, taken) {
                None => {
                    let by = unit.held(holding).unwrap_or_default();
                    self.select_tab(by, project, branch, holding);
                    return holding;
                }
                Some(left) => left,
            },
            None => pane,
        };
        let tabs = unit.tabs().len();
        let at = unit.insert((at + 1).min(tabs), Tab::Single(left), held);
        self.select_tab(held, project, branch, at);
        at
    }
}
