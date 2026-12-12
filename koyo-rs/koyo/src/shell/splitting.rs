//! Splitting a pane with a new one: Split Right (⌘D) and Split Down (⌘⇧D) split the pane the
//! person is in, and the buttons in a pane's header split that pane. The new pane is a launcher,
//! right of the pane split or under it, and takes the keyboard; what's picked in it takes its
//! place. A pinned or a loose page, which is no checkout's, isn't split.

use gpui_kit::{App, Context, Div, InteractiveElement as _, KeyBinding, Window, actions};

use super::Shell;
use crate::keyboard::Intent;
use crate::model::{Edge, NewPane, Pane, Tab};

actions!(
    koyo,
    [
        /// Splits the pane the person is in with a new pane at its right.
        SplitRight,
        /// Splits the pane the person is in with a new pane under it.
        SplitDown
    ]
);

pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("cmd-d", SplitRight, None),
        KeyBinding::new("cmd-shift-d", SplitDown, None),
    ]);
}

impl Shell {
    /// What the window does with Split Right and Split Down.
    pub(super) fn handle_splitting(root: Div, cx: &mut Context<Self>) -> Div {
        root.on_action(cx.listener(|this, _: &SplitRight, window, cx| {
            this.split_current(Edge::Right, window, cx);
        }))
        .on_action(cx.listener(|this, _: &SplitDown, window, cx| {
            this.split_current(Edge::Bottom, window, cx);
        }))
    }

    /// Splits the pane the person is in, at `edge`.
    fn split_current(&mut self, edge: Edge, window: &mut Window, cx: &mut Context<Self>) {
        let current = (self.workspace.tab_shown()).map(|tab| tab.current().id);
        if let Some(target) = current.filter(|_| self.workspace.checkout_shown()) {
            self.split_with_new(target, edge, window, cx);
        }
    }

    /// Splits pane `target` with a launcher pane at `edge`, which the person is then in: what's
    /// picked in it takes its place.
    pub(super) fn split_with_new(
        &mut self,
        target: u64,
        edge: Edge,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let made = Pane::new(NewPane::Launcher);
        let id = made.id;
        self.workspace.push_tab(Tab::Single(made));
        self.place_new(id, target, edge, window, cx);
    }

    /// Moves pane `made`, just opened in a tab of its own, to `edge` of pane `target`, and gives
    /// it the keyboard.
    fn place_new(
        &mut self,
        made: u64,
        target: u64,
        edge: Edge,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.move_beside(made, target, edge) {
            self.focus_pane(made, Intent::NewTab, window, cx);
        }
    }

    /// Moves pane `id` to `edge` of pane `target`, in its tab, unless it's in that tab
    /// already. Whether it moved.
    pub(super) fn move_beside(&mut self, id: u64, target: u64, edge: Edge) -> bool {
        let Some(((project, branch, _), _)) = self.workspace.find_pane(|pane| pane.id == target)
        else {
            return false;
        };
        (self.workspace.unit_mut(project, branch)).is_some_and(|unit| {
            unit.tab_with(id) != unit.tab_with(target) && unit.move_pane(id, target, edge)
        })
    }
}

#[cfg(test)]
mod tests;
