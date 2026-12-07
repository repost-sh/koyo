//! The launcher in a pane: a new tab not yet anything. ⌘T and a tab strip's + open one on the
//! branch the person is in, a split opens one beside the pane split, and a branch shown with no
//! tab has one. What's picked in it takes its place (`BranchUnit::open`).

use std::collections::HashMap;

use gpui_kit::{
    AnyElement, AppContext as _, Context, Entity, IntoElement as _, ParentElement as _,
    Styled as _, Window, div, px,
};

use super::here::Here;
use super::view::{self, Launcher, WIDTH};
use super::Opens;
use crate::keyboard::Intent;
use crate::model::{Content, Pane, PaneKind, Tab, Workspace};
use crate::shell::Shell;

/// How far down its pane the launcher sits.
const TOP: f32 = 72.;

/// The launchers of the panes that show one, by their panes' ids.
#[derive(Default)]
pub struct Panes {
    views: HashMap<u64, Made>,
}

/// A launcher pane's launcher, and the turn its tab was shown at when it last took where it is.
struct Made {
    view: Entity<Launcher>,
    shown_at: u64,
}

impl Panes {
    /// The launcher pane `pane` shows, once it's made.
    pub fn view(&self, pane: u64) -> Option<&Entity<Launcher>> {
        self.views.get(&pane).map(|made| &made.view)
    }

    /// Lets go of the launchers whose panes `workspace` no longer has, and says how many.
    pub fn retain(&mut self, workspace: &Workspace) -> usize {
        let held = self.views.len();
        self.views.retain(|id, _| workspace.find_pane(|pane| pane.id == *id).is_some());
        held - self.views.len()
    }
}

impl Shell {
    /// Makes the launchers of the launcher panes `made` names that have none yet, and has those
    /// of the tab shown take where they are again when it's shown anew. One that starts on the Chat kind reaches the agent host, as a launcher
    /// over the window does (`Shell::open_launcher_on`).
    pub(crate) fn make_launchers(
        &mut self,
        made: Vec<u64>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        for id in made {
            let here = Here::of(self, Opens::Tab, cx);
            let host = here.place.worktree.host;
            let shell = cx.weak_entity();
            let view = cx.new(|cx| view::in_pane((shell, id), here, window, cx));
            if view.read(cx).kind == super::Kind::Chat {
                self.reach_chats(&host, cx);
            }
            let shown_at = self.workspace.pane(id).map_or(0, |pane| pane.shown_at);
            self.launchers.views.insert(id, Made { view, shown_at });
        }
        self.launchers_take_here(cx);
    }

    /// The launchers of the tab shown take where they are again if it's been shown anew since
    /// they last did: what's open and what's been visited changes while a tab is away.
    fn launchers_take_here(&mut self, cx: &mut Context<Self>) {
        let Some(tab) = self.workspace.tab_shown() else {
            return;
        };
        let shown_anew: Vec<(u64, u64)> = (tab.panes().into_iter())
            .filter(|pane| matches!(pane.content, Content::Launcher))
            .filter(|pane| {
                (self.launchers.views.get(&pane.id)).is_some_and(|made| made.shown_at != pane.shown_at)
            })
            .map(|pane| (pane.id, pane.shown_at))
            .collect();
        for (id, shown_at) in shown_anew {
            let here = Here::of(self, Opens::Tab, cx);
            if let Some(made) = self.launchers.views.get_mut(&id) {
                made.shown_at = shown_at;
                made.view.update(cx, |launcher, cx| launcher.take_here(here, cx));
            }
        }
    }

    /// The launcher pane `pane`, after what was picked in it: when the pick took the person to a
    /// tab open already, it goes, as a browser's new tab does, being a tab not yet anything. Filled
    /// by what it opened it's gone already, and with the person still in it, as behind the New
    /// Worktree dialog, it stays.
    pub(crate) fn launcher_left(&mut self, pane: u64, cx: &mut Context<Self>) {
        let launcher = (self.workspace.pane(pane))
            .is_some_and(|pane| matches!(pane.content, Content::Launcher));
        if launcher && !self.is_current(pane) {
            self.close_pane_now(pane, cx);
        }
    }

    /// The launcher pane the person is in, in the tab shown, if they're in one.
    pub(crate) fn launcher_entered(&self) -> Option<u64> {
        let pane = self.workspace.tab_shown()?.current();
        matches!(pane.content, Content::Launcher).then_some(pane.id)
    }

    /// Gives the field of launcher pane `pane` the keyboard, what it holds all selected, as ⌘T
    /// and ⌘L, the `intent`, do in one.
    pub(crate) fn enter_launcher(
        &mut self,
        (pane, intent): (u64, Intent),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.focus_pane(pane, intent, window, cx);
        if let Some(launcher) = self.launchers.view(pane).cloned() {
            launcher.update(cx, |launcher, cx| launcher.select_all(window, cx));
        }
    }

    /// A branch shown with no tab has a launcher pane: the person always has a pane to be in.
    /// The shell is told, as of any change to its tabs, so what goes with a pane once it's gone
    /// (`Shell::let_go_of_what_is_gone`) counts this one.
    pub(crate) fn launcher_on_empty_branch(&mut self, cx: &mut Context<Self>) {
        let empty = (self.workspace.branch()).is_some_and(|unit| unit.tabs().is_empty());
        if empty && self.workspace.checkout_shown() {
            self.workspace.push_tab(Tab::Single(Pane::new(PaneKind::Launcher)));
            cx.notify();
        }
    }

    /// What a launcher pane `pane` shows: its launcher, near the top, as wide as a floating one
    /// is or as the pane, whichever is less.
    pub(crate) fn launcher_content(&self, pane: u64) -> AnyElement {
        let launcher = self.launchers.view(pane).cloned();
        div()
            .size_full()
            .flex()
            .justify_center()
            .pt(px(TOP))
            .px_6()
            .children(launcher.map(|launcher| div().w_full().max_w(px(WIDTH)).child(launcher)))
            .into_any_element()
    }
}
