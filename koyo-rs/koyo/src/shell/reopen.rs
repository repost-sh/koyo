//! ⌘⇧T: the tab closed last comes back where it was, a worktree's on its checkout a loose
//! page among its space's and a pinned page in its tile, each pane making what it showed
//! again (`Shell::make_shown`): its pages at the addresses they showed, its viewers' files as
//! they are on disk, its Editor on the checkout's folder. And the viewers' panes the window or
//! ⌘⇧T brought back, which open their files once their tab is shown.

use std::path::{Path, PathBuf};

use gpui_kit::{Context, Window};

use super::Shell;
use crate::model::{ClosedFrom, ClosedTab, Content, Loose, Pane, Spot, ViewerFile};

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

    /// Opens the worktree's tab closed last again, as `reopen_closed_tab` does, as `(project,
    /// branch, tab)`: what app control's `tab_reopen` brings back. A loose or a pinned page closed
    /// since is the person's, and stays closed for them to bring back.
    pub(crate) fn reopen_closed_checkout_tab(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<(usize, usize, usize)> {
        let checkout = |from: &ClosedFrom| matches!(from, ClosedFrom::Checkout(_));
        match self.reopen_closed(checkout, window, cx)? {
            Spot::Checkout(project, branch, at) => Some((project, branch, at)),
            Spot::Pinned | Spot::Loose(_) => None,
        }
    }

    fn reopen_closed(
        &mut self,
        which: impl Fn(&ClosedFrom) -> bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Spot> {
        let back = self.shared.update(cx, |shared, cx| {
            let (ClosedTab { from, at, tab }, back) = shared.workspace.take_closed(which)?;
            let back = match (from, back) {
                (_, Spot::Checkout(project, branch, place)) => {
                    let place = shared.workspace.restore_tab((project, branch, place), tab);
                    Spot::Checkout(project, branch, place)
                }
                (ClosedFrom::Checkout(_), Spot::Pinned | Spot::Loose(_))
                | (ClosedFrom::Pinned, Spot::Loose(_)) => return None,
                (ClosedFrom::Pinned, Spot::Pinned) => {
                    shared.workspace.restore_pinned(tab);
                    Spot::Pinned
                }
                (ClosedFrom::Loose { project, .. }, back @ (Spot::Pinned | Spot::Loose(_))) => {
                    if let Spot::Loose(space) = back
                        && !shared.workspace.lists_loose_of(space)
                    {
                        shared.show_space_known_by(space, cx);
                    }
                    shared.workspace.add_loose(Loose { tab, project }, at, true);
                    Spot::Loose(shared.workspace.space_shown())
                }
            };
            cx.notify();
            Some(back)
        })?;
        self.make_shown(window, cx);
        self.intend(crate::keyboard::Intent::Reopen);
        self.keys_to_shown_tab(cx);
        Some(back)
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
        let by = self.win;
        let id = self.shared.update(cx, |shared, cx| {
            let (project, branch) = shared.workspace.selected_checkout(by)?;
            let waits = |pane: &&Pane| match &pane.content {
                Content::Viewer(ViewerFile::Unopened(waits)) => waits == path,
                _ => false,
            };
            let unit = shared.workspace.branch(by)?;
            let (at, id) = (unit.tabs().iter().enumerate()).find_map(|(at, tab)| {
                let pane = tab.panes().into_iter().find(waits)?;
                Some((at, pane.id))
            })?;
            shared.show_where_held(by, (project, branch, at), cx);
            cx.notify();
            Some(id)
        })?;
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
        self.shared.update(cx, |shared, _| {
            let Some(tab) = shared.workspace.tab_mut(at) else {
                return;
            };
            for pane in tab.panes_mut() {
                let opened = opened.iter().find(|(id, _)| *id == pane.id);
                if let (Some((_, viewer)), Content::Viewer(file)) = (opened, &mut pane.content) {
                    *file = ViewerFile::Open(viewer.clone());
                }
            }
        });
    }
}
