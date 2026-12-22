//! A checkout's terminals together in one pane, its terminal group: each terminal by its host and
//! its handle, with what its daemon calls it, in the order they joined, and the one the pane
//! shows. A group always holds a terminal: its last one leaving takes the group's pane with it. A
//! checkout has one group at most (`BranchUnit::insert`), and every terminal opened on it joins
//! that one, until the person takes it out into a tab of its own.

use gpui_kit::SharedString;

use super::{BranchUnit, Content, Pane, Tab, TermRef};

/// A terminal of a group, and what its daemon calls it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Grouped {
    pub terminal: TermRef,
    pub title: SharedString,
}

/// A pane of the terminal alone, called what its daemon calls it.
impl From<Grouped> for Pane {
    fn from(alone: Grouped) -> Pane {
        Pane {
            title: alone.title,
            ..Pane::of(Content::Terminal(alone.terminal))
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TerminalGroup {
    terminals: Vec<Grouped>,
    /// The place of the one the pane shows.
    shown: usize,
}

impl TerminalGroup {
    /// A group of `first` alone, shown.
    pub fn of(first: Grouped) -> Self {
        TerminalGroup {
            terminals: vec![first],
            shown: 0,
        }
    }

    /// `terminals` as they were kept, the one at `shown` shown, the last when there's none
    /// there: none with no terminal.
    pub fn kept(terminals: Vec<Grouped>, shown: usize) -> Option<Self> {
        let last = terminals.len().checked_sub(1)?;
        Some(TerminalGroup {
            terminals,
            shown: shown.min(last),
        })
    }

    /// Its terminals, in the order they joined.
    pub fn terminals(&self) -> &[Grouped] {
        &self.terminals
    }

    /// Its terminals, in the order they joined, without what they're called.
    pub fn held(&self) -> impl Iterator<Item = &TermRef> + '_ {
        self.terminals.iter().map(|grouped| &grouped.terminal)
    }

    /// Whether `terminal` is one of it.
    pub fn holds(&self, terminal: &TermRef) -> bool {
        self.held().any(|held| held == terminal)
    }

    /// The terminal the pane shows.
    pub fn shown(&self) -> &Grouped {
        &self.terminals[self.shown]
    }

    /// Shows `terminal`; false when it isn't one of it.
    pub fn show(&mut self, terminal: &TermRef) -> bool {
        let Some(at) = self.place_of(terminal) else {
            return false;
        };
        self.shown = at;
        true
    }

    /// Adds `grouped` after the others, shown when `show`.
    pub fn add(&mut self, grouped: Grouped, show: bool) {
        self.terminals.push(grouped);
        if show {
            self.shown = self.terminals.len() - 1;
        }
    }

    /// Takes in `other`'s terminals after its own, the one shown staying shown.
    pub fn join(&mut self, other: TerminalGroup) {
        self.terminals.extend(other.terminals);
    }

    /// Takes `terminal` out. `None` when it isn't one of it, or it's the only one, as a group
    /// always holds one: what the last one leaving makes of the group's pane is its checkout's
    /// to say. The one shown stays shown; with it taken, the one before it takes over, as a
    /// tab's left neighbour does, or the next for the first.
    pub fn take(&mut self, terminal: &TermRef) -> Option<Grouped> {
        let at = self
            .place_of(terminal)
            .filter(|_| self.terminals.len() > 1)?;
        let taken = self.terminals.remove(at);
        if at < self.shown || (at == self.shown && at > 0) {
            self.shown -= 1;
        }
        Some(taken)
    }

    /// The place of `terminal`, to change: what it's called, or the terminal it is.
    pub fn grouped_mut(&mut self, terminal: &TermRef) -> Option<&mut Grouped> {
        let at = self.place_of(terminal)?;
        self.terminals.get_mut(at)
    }

    fn place_of(&self, terminal: &TermRef) -> Option<usize> {
        self.held().position(|held| held == terminal)
    }
}

impl BranchUnit {
    /// The pane holding its terminal group, and the place of its tab, while it has one.
    pub fn terminal_group(&self) -> Option<(usize, &Pane)> {
        self.tabs().iter().enumerate().find_map(|(at, tab)| {
            let pane = (tab.panes().into_iter()).find(|pane| pane.terminal_group().is_some())?;
            Some((at, pane))
        })
    }

    /// Its terminal group, to change, while it has one.
    pub fn terminal_group_mut(&mut self) -> Option<&mut TerminalGroup> {
        (self.tabs_mut().iter_mut())
            .flat_map(Tab::panes_mut)
            .find_map(Pane::terminal_group_mut)
    }

    /// `tab` as it joins its tabs: a terminal group on it joins the one it has, its pane leaving
    /// `tab`. What's left of `tab`; or, when nothing is, the place of the tab holding its group.
    /// A group on a checkout with none, or the one in `tab` already, stays as it is.
    pub(super) fn join_group(&mut self, tab: Tab) -> Result<Tab, usize> {
        let arriving = (tab.panes().into_iter()).find(|pane| pane.terminal_group().is_some());
        let Some(arriving) = arriving.map(|pane| pane.id) else {
            return Ok(tab);
        };
        let Some((holding, _)) = self.terminal_group() else {
            return Ok(tab);
        };
        let (pane, rest) = match tab {
            Tab::Single(pane) => (pane, None),
            mut tab @ Tab::Split(_) => match tab.take(arriving) {
                Some(pane) => (pane, Some(tab)),
                None => return Ok(tab),
            },
        };
        if let (Content::TerminalGroup(joining), Some(group)) =
            (pane.content, self.terminal_group_mut())
        {
            group.join(joining);
        }
        rest.ok_or(holding)
    }

    /// `pane` as it comes back among its tabs: a terminal group joins the one it has, the pane
    /// going, and the place of the tab holding that group is said instead. Any other pane, or a
    /// group on a checkout with none, comes back as it is.
    pub(super) fn join_group_pane(&mut self, pane: Pane) -> Result<Pane, usize> {
        let Content::TerminalGroup(joining) = pane.content else {
            return Ok(pane);
        };
        let holding = self.terminal_group().map(|(holding, _)| holding);
        match (holding, self.terminal_group_mut()) {
            (Some(holding), Some(group)) => {
                group.join(joining);
                Err(holding)
            }
            _ => Ok(Pane {
                content: Content::TerminalGroup(joining),
                ..pane
            }),
        }
    }
}

#[cfg(test)]
mod tests {
    use koyo_term_control::Handle;

    use super::{Grouped, TerminalGroup};
    use crate::model::TermRef;
    use crate::place::HostId;

    fn terminal(at: u8) -> TermRef {
        TermRef {
            host: HostId::This,
            handle: Handle(format!("term_{at}")),
        }
    }

    fn grouped(at: u8) -> Grouped {
        Grouped {
            terminal: terminal(at),
            title: format!("zsh {at}").into(),
        }
    }

    fn group(ats: &[u8]) -> TerminalGroup {
        TerminalGroup::kept(ats.iter().copied().map(grouped).collect(), 0).unwrap()
    }

    fn held(group: &TerminalGroup) -> Vec<TermRef> {
        group.held().cloned().collect()
    }

    #[test]
    fn a_terminal_taken_out_leaves_the_one_shown_shown_or_its_left_neighbour() {
        let mut terminals = group(&[1, 2, 3]);
        assert!(terminals.show(&terminal(2)));
        assert_eq!(terminals.take(&terminal(1)).map(|taken| taken.terminal), Some(terminal(1)));
        assert_eq!(terminals.shown().terminal, terminal(2), "the one shown stays shown");

        terminals.add(grouped(4), false);
        assert_eq!(
            terminals.shown().terminal,
            terminal(2),
            "a terminal added in the back stays there"
        );
        terminals.show(&terminal(3));
        terminals.take(&terminal(3));
        assert_eq!(terminals.shown().terminal, terminal(2), "the one before it takes over");
        let mut first = group(&[5, 6]);
        first.take(&terminal(5));
        assert_eq!(first.shown().terminal, terminal(6), "the first's place goes to the next");
    }

    #[test]
    fn a_group_keeps_its_last_terminal() {
        let mut terminals = group(&[7]);
        assert!(terminals.take(&terminal(7)).is_none(), "a group always holds one");
        assert!(terminals.take(&terminal(8)).is_none(), "no such terminal");
        assert_eq!(held(&terminals), [terminal(7)]);
    }

    #[test]
    fn a_group_joined_comes_after_and_the_shown_stays() {
        let mut terminals = group(&[1, 2]);
        terminals.show(&terminal(2));
        terminals.join(group(&[3]));
        assert_eq!(held(&terminals), [terminal(1), terminal(2), terminal(3)]);
        assert_eq!(terminals.shown().terminal, terminal(2));
        let kept = TerminalGroup::kept(vec![grouped(1), grouped(2)], 5);
        assert_eq!(
            kept.map(|kept| kept.shown().terminal.clone()),
            Some(terminal(2)),
            "past the last, the last"
        );
        assert!(TerminalGroup::kept(Vec::new(), 0).is_none());
    }
}
