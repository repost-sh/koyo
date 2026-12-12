//! The right panel following the shell: after each change to it, the panel is pointed at the
//! selected worktree as that worktree left it, and what it shows is made if it isn't.

use std::mem;
use std::path::Path;

use gpui_kit::{AppContext as _, Context, Window};

use super::{View, side};
use crate::checkout::Checkout;
use crate::files::FilesPanel;
use crate::shell::Shell;

impl Shell {
    /// Points the right panel at the selected worktree, when its panel has a view, as it was
    /// left, closed on its first view until it's opened: a checkout here at its panels
    /// (`follow_checkout`), a worktree in Cloud setting its environment up at its Environment
    /// panel (`follow_environment`). The keyboard, if the panel's owed it, goes to what takes keys
    /// in what it shows then (`RightPanel::keys`). Runs after each change to the shell.
    pub fn follow_selection(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let views = (self.workspace.selected_checkout()).map_or(&[][..], |at| self.views_at(at));
        let (panel, workspace) = (&mut self.right_panel, &self.workspace);
        let unit = workspace.branch();
        let local = unit.and_then(|unit| unit.local());
        let project = (workspace.project()).and_then(|project| Some(project.here()?.path.as_path()));
        self.status_bar.follow(local.zip(project), cx);
        let selected = match unit {
            Some(unit) if !views.is_empty() => Some(unit.seat()),
            _ => None,
        };
        if panel.selected != selected {
            if let Some(left) = panel.shown() {
                Checkout::show(&left.checkout, false, false, cx);
            }
            panel.selected.clone_from(&selected);
        }
        let (Some(seat), Some(first)) = (selected, views.first()) else {
            return;
        };
        let closed = side::Side {
            open: false,
            view: *first,
        };
        let side = *panel.sides.entry(seat.clone()).or_insert(closed);
        let owed = mem::take(&mut panel.focus);
        match seat.local() {
            Some(root) => self.follow_checkout(root, side, window, cx),
            None => self.follow_environment(&seat, side, cx),
        }
        if owed && let Some(keys) = self.right_panel.keys(cx) {
            window.focus(&keys, cx);
        }
    }

    /// Points the panels of the checkout at `root`, selected, at what's shown, as `side` says:
    /// its file tree at the file the shown tab shows; makes what it shows now if it isn't made;
    /// colours the checkout's diffs while its Changes tab is shown. Its panels read the
    /// checkout's files and git, here.
    fn follow_checkout(
        &mut self,
        root: &Path,
        side::Side { open, view }: side::Side,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let diffs_shown = (self.workspace.tab_shown())
            .is_some_and(|tab| tab.any_pane(&|pane| pane.changes().is_some()));
        let panel = &mut self.right_panel;
        panel.make_panels(root, window, cx);
        let Some(panels) = panel.checkouts.get_mut(root) else {
            return;
        };
        let checkout = panels.checkout.clone();
        Checkout::show(&checkout, true, diffs_shown, cx);
        if open && view == View::Changes {
            panels.changes(window, cx);
        }
        if open && view == View::Files && panels.files.is_none() {
            let files = cx.new(|cx| FilesPanel::new(checkout.clone(), cx));
            (panels._subscriptions).push(cx.subscribe_in(&files, window, Self::files_event));
            panels.files = Some(files);
        }
        if let Some(files) = panels.files.clone() {
            let shown = self.shown_file(window, cx);
            let active = shown.and_then(|file| file.read(cx).relative.clone());
            FilesPanel::set_active(&files, active, cx);
        }
    }
}
