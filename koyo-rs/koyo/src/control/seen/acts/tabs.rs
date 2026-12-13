//! Acts on tabs and panes: opened on a worktree, selected, moved in their strip, closed and
//! reopened, split, given the keyboard, resized and taken out of their split, each on a pane
//! found again by its id.

use gpui_kit::{App, Window};
use koyo_app_control::ops::shared::PaneSpec;
use koyo_app_control::{ControlError, Reach};

use super::super::open;
use super::super::resolve::TabAt;
use super::super::targets::{ClosedAt, PaneAt, WorktreeAt};
use super::super::{Seen, try_update_shell};
use crate::model::{self, Pane, Tab};
use crate::shell::{Shell, ToAsk};

/// What closing a tab or a pane takes with it: the title of what closes, the files whose
/// unsaved edits it loses, and the chats at work it stops.
pub(crate) struct Closing {
    pub title: String,
    pub files: Vec<String>,
    pub chats: Vec<String>,
}

impl Seen<'_> {
    /// Opens the pane `spec` describes on `worktree`, as the New Tab menu would, in a tab of its
    /// own: after the shown tab when `beside`, else after the last; shown when `shown`, else out
    /// of sight with the window kept where it was. A kind beyond the window's own panes opens
    /// through this Mac; a terminal `spec` names is found as `terminal` finds it.
    pub fn open_on(
        &mut self,
        worktree: &WorktreeAt,
        spec: &PaneSpec,
        place: (bool, bool),
    ) -> Result<PaneAt, ControlError> {
        open::check(spec)?;
        let terminal = (spec.terminal.as_deref())
            .map(|handle| self.terminal(handle))
            .transpose()?;
        let caller = self.caller;
        let cx = match spec.kind.reach() {
            Reach::Window => &mut *self.cx,
            Reach::Browser | Reach::Person | Reach::Disk | Reach::Mac => self.mac().app(),
        };
        let opened = try_update_shell(cx, |shell, window, cx| {
            let at = worktree.find(&shell.workspace)?;
            open::open_on(shell, (caller, at), (spec, terminal.as_ref()), place, window, cx)
        })?;
        Ok(PaneAt::of(opened))
    }

    /// Browser pane `pane`, which this call just opened, is an agent's page from its making,
    /// and opens in the browser engine, the caller's page from then on.
    pub fn agents_page_made(&mut self, pane: PaneAt) -> Result<(), ControlError> {
        let caller = self.caller;
        try_update_shell(self.mac().app(), |shell, window, cx| {
            open::agents_page_made(shell, pane.id(), cx);
            open::open_agents_page(shell, Some(caller), pane.id(), window, cx);
            Ok(())
        })
    }

    /// Shows the tab holding `pane`.
    pub fn select_tab(&mut self, pane: PaneAt) -> Result<(), ControlError> {
        self.change(|shell, window, cx| {
            let (project, branch, tab) = pane.find(&shell.workspace)?;
            shell.workspace.select_tab(project, branch, tab);
            shell.follow_selection(window, cx);
            cx.notify();
            Ok(())
        })
    }

    /// Moves the tab holding `pane` to place `to` in its strip, the last when past it.
    pub fn move_tab(&mut self, pane: PaneAt, to: usize) -> Result<(), ControlError> {
        self.change(|shell, _, cx| {
            let (project, branch, from) = pane.find(&shell.workspace)?;
            let Some(unit) = shell.workspace.unit_mut(project, branch) else {
                return Err(ControlError::not_found("The pane's worktree went away."));
            };
            let to = to.min(unit.tabs().len() - 1);
            unit.move_tab(from, to);
            cx.notify();
            Ok(())
        })
    }

    /// What closing the tab holding `pane`, or with `whole_tab` false the pane alone, takes
    /// with it.
    pub fn closing(&mut self, pane: PaneAt, whole_tab: bool) -> Result<Closing, ControlError> {
        self.change(|shell, window, cx| {
            let (at, ask) = to_ask(shell, pane, whole_tab, window, cx)?;
            let title = (shell.workspace.tab(at))
                .and_then(|tab| {
                    (tab.panes().into_iter()).find(|shown| whole_tab || shown.id == pane.id())
                })
                .map(|shown| shown.title.to_string())
                .unwrap_or_default();
            Ok(Closing {
                title,
                files: ask.unsaved_paths(cx),
                chats: ask.chats().to_vec(),
            })
        })
    }

    /// Closes the tab holding `pane`, keeping it to reopen, or with `whole_tab` false takes the
    /// pane alone out of it, the tab with it when it's the only one: refused with
    /// `unsaved_changes` when an editor closed has unsaved edits, and with `chat_at_work` when a
    /// chat it stops is at work, unless `discards`. The files whose edits it discarded.
    pub fn close(
        &mut self,
        pane: PaneAt,
        whole_tab: bool,
        discards: bool,
    ) -> Result<Vec<String>, ControlError> {
        self.change(|shell, window, cx| {
            let (at, ask) = to_ask(shell, pane, whole_tab, window, cx)?;
            let files = ask.unsaved_paths(cx);
            if !discards {
                if !files.is_empty() {
                    return Err(ControlError::unsaved_changes(&files));
                }
                if !ask.chats().is_empty() {
                    return Err(ControlError::chat_at_work(ask.chats()));
                }
            }
            if whole_tab {
                shell.close_tab_now(at, cx);
            } else {
                shell.close_pane_now(pane.id(), cx);
            }
            Ok(files)
        })
    }

    /// Opens `closed` again, on its checkout at its place, and shows it: its first pane.
    pub fn reopen(&mut self, closed: &ClosedAt) -> Result<PaneAt, ControlError> {
        self.change(|shell, window, cx| {
            let at = shell
                .reopen_closed_checkout_tab(closed.known_by(), window, cx)
                .ok_or_else(|| ControlError::not_found("No closed tab is left to reopen."))?;
            let pane = (shell.workspace.tab(at))
                .map(|tab| tab.first().id)
                .ok_or_else(|| ControlError::internal("The tab reopened went away."))?;
            Ok(PaneAt::of(pane))
        })
    }

    /// Splits `target` with `pane`, of the same worktree, at its `edge`. The split's tab is shown
    /// when `shown`; else the tab its worktree showed stays shown. A page `pane` holds opens in
    /// the browser engine, the caller's page from then on when it's `made` for this call.
    pub fn split(
        &mut self,
        (target, pane): (PaneAt, PaneAt),
        edge: model::Edge,
        (shown, made): (bool, bool),
    ) -> Result<(), ControlError> {
        let opener = made.then_some(self.caller);
        self.change(|shell, window, cx| {
            let (project, branch, _) = target.find(&shell.workspace)?;
            let unit = (shell.workspace.unit_mut(project, branch))
                .ok_or_else(|| ControlError::not_found("The pane's worktree went away."))?;
            if unit.tab_with(pane.id()).is_none() {
                return Err(ControlError::invalid_input(
                    "That pane is open on another worktree, so it can't split this one.",
                ));
            }
            let showing = unit.shown_tab().map(|tab| tab.first().id);
            if !unit.move_pane(pane.id(), target.id(), edge) {
                return Err(ControlError::invalid_input("A pane can't split itself."));
            }
            if shown {
                open::show_worktree(shell, (project, branch), window, cx);
            } else if let Some(at) = showing.and_then(|first| unit.tab_with(first)) {
                unit.show(at);
            }
            open::open_agents_page(shell, opener, pane.id(), window, cx);
            cx.notify();
            Ok(())
        })
    }

    /// Shows the tab holding `pane`, and gives the pane the keyboard.
    pub fn focus(&mut self, pane: PaneAt) -> Result<(), ControlError> {
        self.change(|shell, window, cx| {
            pane.find(&shell.workspace)?;
            shell.focus_pane(pane.id(), crate::keyboard::Intent::PaneFocus, window, cx);
            Ok(())
        })
    }

    /// Gives `pane` `ratio` of the split directly holding it.
    pub fn resize(&mut self, pane: PaneAt, ratio: f32) -> Result<(), ControlError> {
        self.change(|shell, _, cx| {
            let at = pane.find(&shell.workspace)?;
            let tab = (shell.workspace.tab_mut(at))
                .ok_or_else(|| ControlError::not_found("The pane's tab went away."))?;
            if !give(tab, pane.id(), ratio) {
                return Err(ControlError::invalid_input(format!(
                    "Pane {} has its tab to itself, so no split holds it.",
                    pane.id()
                )));
            }
            cx.notify();
            Ok(())
        })
    }

    /// Takes `pane` out of its split into a tab of its own right after its tab; a tab's only
    /// pane stays where it is.
    pub fn detach(&mut self, pane: PaneAt) -> Result<(), ControlError> {
        self.change(|shell, _, cx| {
            let (project, branch, at) = pane.find(&shell.workspace)?;
            let unit = (shell.workspace.unit_mut(project, branch))
                .ok_or_else(|| ControlError::not_found("The pane's worktree went away."))?;
            if matches!(unit.tabs()[at], Tab::Split(_)) {
                unit.pane_to_tab(pane.id(), at + 1);
                cx.notify();
            }
            Ok(())
        })
    }
}

/// Where the tab holding `pane` is, and what closing it needs agreed: every pane of the tab
/// when `whole_tab`, else the pane's own.
fn to_ask(
    shell: &Shell,
    pane: PaneAt,
    whole_tab: bool,
    window: &Window,
    cx: &App,
) -> Result<(TabAt, ToAsk), ControlError> {
    let at = pane.find(&shell.workspace)?;
    let tab = (shell.workspace.tab(at))
        .ok_or_else(|| ControlError::not_found("The pane's tab went away."))?;
    let closing: Vec<&Pane> = (tab.panes().into_iter())
        .filter(|shown| whole_tab || shown.id == pane.id())
        .collect();
    Ok((at, shell.to_ask(&closing, window, cx)))
}

/// Gives pane `id` `ratio` of the split in `tab` directly holding it; false when none does.
fn give(tab: &mut Tab, id: u64, ratio: f32) -> bool {
    let Tab::Split(split) = tab else {
        return false;
    };
    let first = matches!(&split.first, Tab::Single(pane) if pane.id == id);
    let second = matches!(&split.second, Tab::Single(pane) if pane.id == id);
    if first || second {
        split.ratio = if first { ratio } else { 1. - ratio };
        return true;
    }
    give(&mut split.first, id, ratio) || give(&mut split.second, id, ratio)
}
