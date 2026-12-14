//! ⌘⇧T: the tab or pane closed last comes back where it was, a worktree's on its checkout, a
//! pane in its split, a loose page among its space's and a pinned page in its tile; or the one a
//! close's number names (`tab_reopen`); each pane making what it showed
//! again (`Shell::make_shown`): its pages at the addresses they showed, its viewers' files as
//! they are on disk, its Editor on the checkout's folder. And the viewers' panes the window or
//! ⌘⇧T brought back, which open their files once their tab is shown.

use std::path::{Path, PathBuf};

use gpui_kit::{Context, Window};

use super::Shell;
use crate::model::{Back, ClosedFrom, ClosedPane, ClosedTab, Content, Loose, Pane, Spot, ViewerFile};

impl Shell {
    /// Opens the tab closed last again where it was, and shows it: a worktree's tab on its
    /// checkout at its place, a loose page among its space's at its place, its space shown, and a
    /// pinned page in its tile. Where it went back, unless no tab was closed.
    pub(crate) fn reopen_closed_tab(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Spot> {
        self.reopen_closed(|_| true, window, cx)
    }

    /// Opens the worktree's tab or pane closed last again, as `reopen_closed_tab` does, or the
    /// one kept by `number`: what app control's `tab_reopen` brings back. The pane that came
    /// back, a tab's first. A loose or a pinned page closed since is the person's, and stays
    /// closed for them to bring back.
    pub(crate) fn reopen_closed_checkout(
        &mut self,
        number: Option<u64>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<u64> {
        let checkout = |from: &ClosedFrom| matches!(from, ClosedFrom::Checkout(_));
        let taken = match number {
            Some(number) => self.workspace.take_closed_numbered(number),
            None => self.workspace.take_closed(checkout),
        }?;
        let pane = match &taken {
            Back::Tab(closed, _) => closed.tab.first().id,
            Back::Pane(closed, _) => closed.pane.id,
        };
        match self.put_closed_back(taken, window, cx)? {
            Spot::Checkout(..) => Some(pane),
            Spot::Pinned | Spot::Loose(_) => None,
        }
    }

    fn reopen_closed(
        &mut self,
        which: impl Fn(&ClosedFrom) -> bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Spot> {
        let taken = self.workspace.take_closed(which)?;
        self.put_closed_back(taken, window, cx)
    }

    /// Puts what a close took back where it goes, and shows it: where it went.
    fn put_closed_back(
        &mut self,
        back: Back,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Spot> {
        let (ClosedTab { from, at, tab }, back) = match back {
            Back::Tab(closed, spot) => (closed, spot),
            Back::Pane(ClosedPane { at, pane, taken, .. }, (project, branch)) => {
                let place = self.workspace.restore_pane((project, branch, at), pane, &taken);
                return Some(self.shown_back(Spot::Checkout(project, branch, place), window, cx));
            }
        };
        let back = match (from, back) {
            (_, Spot::Checkout(project, branch, place)) => {
                let place = self.workspace.restore_tab((project, branch, place), tab);
                Spot::Checkout(project, branch, place)
            }
            (ClosedFrom::Checkout(_), Spot::Pinned | Spot::Loose(_))
            | (ClosedFrom::Pinned, Spot::Loose(_)) => return None,
            (ClosedFrom::Pinned, Spot::Pinned) => {
                self.workspace.restore_pinned(tab);
                Spot::Pinned
            }
            (ClosedFrom::Loose { project, .. }, back @ (Spot::Pinned | Spot::Loose(_))) => {
                if let Spot::Loose(space) = back
                    && !self.workspace.lists_loose_of(space)
                {
                    self.show_space_known_by(space, cx);
                }
                self.workspace.add_loose(Loose { tab, project }, at, true);
                Spot::Loose(self.workspace.space_shown())
            }
        };
        Some(self.shown_back(back, window, cx))
    }

    /// Shows what came back at `back`, the keyboard in it.
    fn shown_back(&mut self, back: Spot, window: &mut Window, cx: &mut Context<Self>) -> Spot {
        self.make_shown(window, cx);
        self.intend(crate::keyboard::Intent::Reopen);
        self.keys_to_shown_tab(cx);
        back
    }

    /// Shows the selected checkout's viewer's tab brought back with the window for the file
    /// at `path`, if one still waits to be shown, and opens the file in it: its pane, so
    /// opening it again finds that tab rather than making another.
    pub(crate) fn open_brought_back(
        &mut self,
        path: &Path,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<u64> {
        let (project, branch) = self.workspace.selected_checkout()?;
        let waits = |pane: &&Pane| match &pane.content {
            Content::Viewer(ViewerFile::Unopened(waits)) => waits == path,
            _ => false,
        };
        let unit = self.workspace.branch()?;
        let (at, id) = (unit.tabs().iter().enumerate()).find_map(|(at, tab)| {
            let pane = tab.panes().into_iter().find(waits)?;
            Some((at, pane.id))
        })?;
        self.workspace.select_tab(project, branch, at);
        self.make_shown(window, cx);
        Some(id)
    }

    /// The viewers' panes of the tab back at `at`, as `(project, branch, tab)`, which is
    /// shown, open the `files` they showed, by their panes' ids.
    pub(super) fn reopen_viewers(
        &mut self,
        at: (usize, usize, usize),
        files: &[(u64, PathBuf)],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if files.is_empty() {
            return;
        }
        let opened: Vec<_> = (files.iter())
            .filter_map(|(id, path)| Some((*id, self.viewer_pane(path.clone(), window, cx)?)))
            .collect();
        let Some(tab) = self.workspace.tab_mut(at) else {
            return;
        };
        for pane in tab.panes_mut() {
            let opened = opened.iter().find(|(id, _)| *id == pane.id);
            if let (Some((_, viewer)), Content::Viewer(file)) = (opened, &mut pane.content) {
                *file = ViewerFile::Open(viewer.clone());
            }
        }
    }
}
