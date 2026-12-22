//! Terminals on the checkouts: each joins its checkout's terminal group as it's opened, and
//! leaves it only when the person takes it out into a tab of its own, alone in its pane or on a
//! side of a split, until they put it back. Each is known by its host and its handle, and stays
//! that terminal wherever it moves; a pane whose terminal ended for good takes the one opened in
//! its place (`renew_terminal`).

use gpui_kit::SharedString;

use super::{
    BranchUnit, CliChatPane, ClosedFrom, Content, Grouped, Pane, PaneKind, Tab, TermRef,
    TerminalGroup, Win, Workspace,
};
use crate::place::{HostId, Seat};

impl Workspace {
    /// Adds `grouped` to the terminal group of the checkout `worktree`, which gets one in a tab of
    /// its own after its tabs when it has none; when `select`, the group shows it, and its tab is
    /// shown. The group's pane, unless no such checkout is listed.
    pub fn add_terminal(&mut self, worktree: &Seat, grouped: Grouped, select: bool) -> Option<u64> {
        let (project, branch) = self.unit_at(worktree)?;
        let unit = self.unit_mut(project, branch)?;
        let Some(group) = unit.terminal_group_mut() else {
            let pane = Pane::of(Content::TerminalGroup(TerminalGroup::of(grouped)));
            return self.add_pane_tab(worktree, pane, select);
        };
        group.add(grouped, select);
        let (at, pane) = unit.terminal_group().map(|(at, pane)| (at, pane.id))?;
        if select {
            let by = unit.held(at).unwrap_or_default();
            self.select_tab(by, project, branch, at);
        }
        Some(pane)
    }

    /// Adds `grouped`'s terminal on the checkout `worktree` in a pane of its own, out of its
    /// terminal group: when `select`, shown, in the place of the launcher the person is in, if
    /// they're in one, else in a tab after the others. Its pane, unless no such checkout is
    /// listed.
    pub fn add_terminal_alone(
        &mut self,
        worktree: &Seat,
        grouped: Grouped,
        select: bool,
    ) -> Option<u64> {
        self.add_pane_tab(worktree, grouped.into(), select)
    }

    /// Adds a tab of `pane` on the checkout `worktree`, shown when `select`: its id, unless
    /// no such checkout is listed.
    pub(super) fn add_pane_tab(
        &mut self,
        worktree: &Seat,
        pane: Pane,
        select: bool,
    ) -> Option<u64> {
        let (project, branch) = self.unit_at(worktree)?;
        let held = self.unit_holder(project, branch);
        let unit = &mut self.projects[project].branches[branch];
        let pane_id = pane.id;
        if select {
            unit.open(held, usize::MAX, Tab::Single(pane));
            self.select_branch(held, project, branch);
        } else {
            unit.push(Tab::Single(pane), held);
        }
        Some(pane_id)
    }

    /// The pane holding `terminal`, shown or not: where its tab is, as `(project, branch, tab)`,
    /// and the pane's id.
    pub fn pane_of_terminal(&self, terminal: &TermRef) -> Option<((usize, usize, usize), u64)> {
        self.find_pane(|pane| pane.holds_terminal(terminal))
    }

    /// Shows `terminal` in window `by`: its group shows it, and `by` shows its tab. The pane
    /// holding it, if one does.
    pub fn show_terminal(&mut self, by: Win, terminal: &TermRef) -> Option<u64> {
        let ((project, branch, at), pane) = self.pane_of_terminal(terminal)?;
        let unit = self.unit_mut(project, branch)?;
        if let Some(group) = unit.pane_mut(pane).and_then(Pane::terminal_group_mut) {
            group.show(terminal);
        }
        self.select_tab(by, project, branch, at);
        Some(pane)
    }

    /// Takes `terminal` out of its checkout's terminal group into a tab of its own right after
    /// the group's, held by the window holding that tab: the group's only terminal takes the
    /// group's pane for its own. Its pane; none when no group holds it. What's shown stays.
    pub fn detach_terminal(&mut self, terminal: &TermRef) -> Option<u64> {
        let holding = |pane: &Pane| {
            pane.terminal_group()
                .is_some_and(|group| group.holds(terminal))
        };
        let ((project, branch, at), group_pane) = self.find_pane(holding)?;
        let unit = self.unit_mut(project, branch)?;
        let pane = unit.pane_mut(group_pane)?;
        let group = pane.terminal_group_mut()?;
        let Some(taken) = group.take(terminal) else {
            pane.title = group.shown().title.clone();
            pane.content = Content::Terminal(terminal.clone());
            return Some(group_pane);
        };
        let alone = Pane::from(taken);
        let alone_id = alone.id;
        self.insert_tab_after((project, branch, at), Tab::Single(alone));
        Some(alone_id)
    }

    /// Puts the terminal of pane `pane`, a terminal of its own, back in its checkout's terminal
    /// group, which shows it: out of its split, or with its tab. On a checkout with no group, the
    /// pane becomes its group. The group's pane; none when `pane` isn't a terminal of its own on a
    /// checkout.
    pub fn attach_terminal(&mut self, pane: u64) -> Option<u64> {
        let ((project, branch, _), _) = self.find_pane(|found| found.id == pane)?;
        let unit = self.unit_mut(project, branch)?;
        let grouping = unit.terminal_group().is_some();
        let alone = unit.pane_mut(pane)?;
        let Content::Terminal(terminal) = &alone.content else {
            return None;
        };
        let grouped = Grouped {
            terminal: terminal.clone(),
            title: alone.title.clone(),
        };
        if grouping {
            unit.close_pane(pane);
            unit.terminal_group_mut()?.add(grouped, true);
        } else {
            alone.title = PaneKind::TerminalGroup.new_tab_title().into();
            alone.content = Content::TerminalGroup(TerminalGroup::of(grouped));
        }
        unit.terminal_group().map(|(_, group)| group.id)
    }

    /// Whether `terminal` is one of a terminal group's.
    pub fn is_grouped(&self, terminal: &TermRef) -> bool {
        (self.panes_on_checkouts()).any(|(_, pane)| {
            pane.terminal_group()
                .is_some_and(|group| group.holds(terminal))
        })
    }

    /// Every pane on the checkouts, split or not, with its checkout.
    fn panes_on_checkouts(&self) -> impl Iterator<Item = (&BranchUnit, &Pane)> {
        self.projects.iter().flat_map(|project| {
            project.branches.iter().flat_map(|unit| {
                (unit.tabs().iter().flat_map(Tab::panes)).map(move |pane| (unit, pane))
            })
        })
    }

    /// The chats that run in their provider's own CLI in the panes shown, each with its
    /// checkout.
    pub fn cli_chats(&self) -> impl Iterator<Item = (&BranchUnit, &CliChatPane)> {
        self.panes_on_checkouts()
            .filter_map(|(worktree, pane)| Some((worktree, pane.cli_chat()?)))
    }

    /// The chats that run in their provider's own CLI in the panes of the checkout `worktree`.
    pub fn cli_chats_on(&self, worktree: &Seat) -> impl Iterator<Item = &CliChatPane> {
        let unit = (self.unit_at(worktree))
            .map(|(project, branch)| &self.projects[project].branches[branch]);
        (unit.into_iter())
            .flat_map(|unit| unit.tabs().iter().flat_map(Tab::panes))
            .filter_map(Pane::cli_chat)
    }

    /// The ids of the chats that run in their provider's own CLI that a pane shows or a tab
    /// closed lately holds, which ⌘⇧T may open again, each with the host of its checkout: none
    /// for a closed tab's whose checkout isn't listed now.
    pub fn cli_chats_held(&self) -> impl Iterator<Item = (&str, Option<HostId>)> {
        let closed = self.closed.iter().flat_map(|(_, kept)| {
            let host = match &kept.from() {
                ClosedFrom::Checkout(id) => (self.unit_of(id))
                    .map(|(project, branch)| self.projects[project].branches[branch].host),
                ClosedFrom::Loose { .. } | ClosedFrom::Pinned => None,
            };
            kept.panes().into_iter().map(move |pane| (host, pane))
        });
        (self.panes_on_checkouts().map(|(unit, pane)| (Some(unit.host), pane)))
            .chain(closed)
            .filter_map(|(host, pane)| Some((pane.cli_chat()?.chat.id.as_str(), host)))
    }

    /// Every terminal the panes hold, with its checkout: a terminal pane's, a terminal group's,
    /// and the one a chat's CLI runs in.
    pub fn terminals_held(&self) -> impl Iterator<Item = (&BranchUnit, &TermRef)> {
        self.panes_on_checkouts()
            .flat_map(|(worktree, pane)| pane.terminals().map(move |terminal| (worktree, terminal)))
    }

    /// The terminals of the tabs closed lately, which ⌘⇧T may open again.
    pub fn closed_terminals(&self) -> impl Iterator<Item = &TermRef> {
        (self.closed.iter())
            .flat_map(|(_, kept)| kept.panes())
            .flat_map(Pane::terminals)
    }

    /// Lets go of `terminal`, wherever it is: out of its terminal group, or its pane out of its
    /// split or with its tab, as a group's pane goes with its last terminal.
    pub fn let_go_terminal(&mut self, terminal: &TermRef) {
        let Some(((project, branch, _), pane)) = self.pane_of_terminal(terminal) else {
            return;
        };
        let Some(unit) = self.unit_mut(project, branch) else {
            return;
        };
        let left_group = (unit.pane_mut(pane).and_then(Pane::terminal_group_mut))
            .is_some_and(|group| group.take(terminal).is_some());
        if !left_group {
            unit.close_pane(pane);
        }
    }

    /// The pane of the chat whose CLI `terminal` drew opens the chat's CLI again once it's
    /// shown: the terminal ended, or never ran where the pane is now.
    pub fn forget_cli_chat_terminal(&mut self, terminal: &TermRef) {
        let Some(pane) = self.pane_holding_mut(terminal) else {
            return;
        };
        if let Content::CliChat(chat) = &mut pane.content {
            chat.terminal = None;
        }
    }

    /// Names `terminal` `title`: its pane, or its line in its terminal group. Whether that
    /// changed it.
    pub fn retitle_terminal(&mut self, terminal: &TermRef, title: SharedString) -> bool {
        let Some(pane) = self.pane_holding_mut(terminal) else {
            return false;
        };
        let held = match pane.terminal_group_mut() {
            Some(group) => group
                .grouped_mut(terminal)
                .map(|grouped| &mut grouped.title),
            None => Some(&mut pane.title),
        };
        match held {
            Some(held) if *held != title => {
                *held = title;
                true
            }
            Some(_) | None => false,
        }
    }

    /// The pane that showed `was`, a terminal that ended for good, shows `now` instead, called
    /// `title`, in the same place: on its own, in its group, or as its chat's CLI. Whether a pane
    /// open now showed `was`.
    pub fn renew_terminal(&mut self, was: &TermRef, now: TermRef, title: SharedString) -> bool {
        let Some(pane) = self.pane_holding_mut(was) else {
            return false;
        };
        match &mut pane.content {
            Content::Terminal(terminal) => {
                *terminal = now;
                pane.title = title;
            }
            Content::TerminalGroup(group) => {
                if let Some(grouped) = group.grouped_mut(was) {
                    *grouped = Grouped {
                        terminal: now,
                        title,
                    };
                }
            }
            Content::CliChat(chat) => chat.terminal = Some(now),
            _ => return false,
        }
        true
    }

    /// The pane of the chat `chat` in its provider's own CLI on a checkout of `host`, which has no
    /// terminal yet, is drawn by `terminal` from now on. Whether one was waiting for it.
    pub fn open_cli_chat(&mut self, host: HostId, chat: &str, terminal: TermRef) -> bool {
        let waiting = |pane: &Pane| {
            (pane.cli_chat()).is_some_and(|cli| cli.chat.id == chat && cli.terminal.is_none())
        };
        let Some(((project, branch, _), pane)) = self.find_pane(waiting) else {
            return false;
        };
        let Some(unit) = self
            .unit_mut(project, branch)
            .filter(|unit| unit.host == host)
        else {
            return false;
        };
        match unit.pane_mut(pane).map(|pane| &mut pane.content) {
            Some(Content::CliChat(cli)) => {
                cli.terminal = Some(terminal);
                true
            }
            _ => false,
        }
    }

    /// The pane open now that holds `terminal`, to change.
    fn pane_holding_mut(&mut self, terminal: &TermRef) -> Option<&mut Pane> {
        let ((project, branch, _), pane) = self.pane_of_terminal(terminal)?;
        self.unit_mut(project, branch)?.pane_mut(pane)
    }
}

#[cfg(test)]
mod tests;
