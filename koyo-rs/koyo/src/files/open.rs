//! Files opened on the selected checkout, from a link in a terminal or a chat, a chat's
//! changed files, Go to File or an agent: a picture, a drawing or a PDF in a viewer's tab of
//! its own, one for each file, a file open already shown where it is; anything else in the
//! checkout's Editor (`shell/editor_tab.rs`). Each file opened is noted for Go to File.

use std::path::PathBuf;

use gpui_kit::{AppContext as _, Context, Entity, Window};

use super::{ViewerPane, WantsText};
use crate::editor::{self, Show};
use crate::go_to_file;
use crate::model::Pane;
use crate::shell::{Place, Shared, Shell, heard_where_held};
use crate::viewer::{self, Viewer};

impl Shell {
    /// Opens the file `place` names on the selected checkout, as the person asks: shown, in
    /// the Editor where they ask for it (`shell/editor_tab.rs`), and with `focus` taking the
    /// keyboard. The pane it's in; `None` with no checkout selected.
    pub fn open_file(
        &mut self,
        place: editor::Place,
        focus: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<u64> {
        self.open_file_at(place, self.place_asked(cx), focus, window, cx)
    }

    /// Opens the file `place` names at `at` on the selected checkout, which notes it for Go
    /// to File: in the Editor there, which a remote worktree's file always opens in, as its
    /// workbench shows pictures itself; or, a picture, a drawing or a PDF, in its viewer's tab,
    /// shown or out of sight right after the tab shown, as what an agent opens is. A viewer's
    /// file has a tab of its own, beside no pane.
    pub(crate) fn open_file_at(
        &mut self,
        place: editor::Place,
        at: Place,
        focus: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<u64> {
        let unit = self.shared.read(cx).workspace.branch(self.win)?;
        let Some(root) = unit.local().map(std::path::Path::to_owned) else {
            return self.edit_at(Some(Show::File(place)), at, focus, window, cx);
        };
        go_to_file::opened(&root, &place.path, cx);
        let path = root.join(&place.path);
        if viewer::kind(&path).is_none() {
            return self.edit_at(Some(Show::File(place)), at, focus, window, cx);
        }
        let at = match at {
            Place::Beside(_) => Place::Shown,
            Place::Shown | Place::After(_) => at,
        };
        let pane = self.viewer_pane_at(path, at, window, cx)?;
        if focus {
            let viewer = (self.shared.read(cx).workspace.branch(self.win))
                .and_then(|unit| unit.pane(pane))
                .and_then(Pane::viewer)
                .cloned();
            if let Some(viewer) = viewer {
                viewer.update(cx, |viewer, cx| viewer.focus(window, cx));
            }
            self.enter_pane(pane, cx);
        }
        cx.notify();
        Some(pane)
    }

    /// The pane of the selected checkout showing the file at `path` as what it is: the one
    /// open, or brought back with the window and opened now, its tab shown when `at` says;
    /// or a new one in a tab of its own at `at`.
    fn viewer_pane_at(
        &mut self,
        path: PathBuf,
        at: Place,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<u64> {
        let by = self.win;
        let (project, branch) = self.shared.read(cx).workspace.selected_checkout(by)?;
        if at == Place::Shown
            && let Some(brought_back) = self.open_brought_back(&path, window, cx)
        {
            return Some(brought_back);
        }
        let unit = self.shared.read(cx).workspace.branch(by)?;
        let open = (unit.tabs().iter().enumerate()).find_map(|(tab, panes)| {
            let pane = (panes.panes().into_iter())
                .find(|pane| pane.viewed(cx).as_deref() == Some(path.as_path()))?;
            Some(((project, branch, tab), pane.id))
        });
        if let Some(open) = open {
            return Some(
                self.shared
                    .update(cx, |shared, cx| shared.show_one(by, open, at, cx)),
            );
        }
        let pane = match self.viewer_pane(path.clone(), window, cx) {
            Some(made) => Pane::of_viewer(made, cx),
            None => Pane::of_unopened_viewer(path),
        };
        (self.shared).update(cx, |shared, cx| shared.place_one(by, at, |_, _| pane, cx))
    }

    /// The pane showing the file at `path`, on the selected checkout, as what it is, its
    /// viewer reading it again as the checkout says it's written; `None` for a file the Editor
    /// shows.
    pub(crate) fn viewer_pane(
        &mut self,
        path: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Entity<ViewerPane>> {
        let kind = viewer::kind(&path)?;
        self.follow_selection(window, cx);
        let checkout = self.shared.read(cx).checkouts.selected(self.win).cloned();
        let viewer = cx.new(|cx| Viewer::new(path.clone(), kind, cx));
        let pane = cx.new(|cx| ViewerPane::new(path, viewer, checkout.as_ref(), cx));
        let held = |shared: &Shared, pane: &Entity<ViewerPane>, _: &gpui_kit::App| {
            (shared.workspace)
                .locate(|found| found.viewer() == Some(pane))
                .map(|located| located.spot)
        };
        heard_where_held(&self.shared, &pane, held, Self::wants_text, cx).detach();
        Some(pane)
    }

    /// A drawing's text asked for over its viewer, heard by the window holding its pane: the
    /// Editor opens the file there, and takes the keyboard.
    fn wants_text(
        &mut self,
        pane: &Entity<ViewerPane>,
        _: &WantsText,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let place = editor::Place::file(pane.read(cx).path.clone());
        self.edit(Show::File(place), true, window, cx);
    }
}

