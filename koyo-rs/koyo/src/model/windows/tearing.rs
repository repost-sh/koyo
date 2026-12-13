//! Tearing a tab, a loose page, a worktree or a project off the window holding it into a window of
//! its own, and bringing it back. Any window tears off what it holds; what's torn off goes back to
//! the window it came from as its window closes, and "Restore to This Window" brings it back to any
//! window it came from, directly or through windows torn off in between.

use super::{BranchUnit, Torn, Whole, Win, Workspace};

impl Workspace {
    /// The number the next window torn off goes by: one no window torn off before had, so what
    /// was meant for one that closed never reaches another.
    fn next_torn(&mut self) -> u64 {
        self.torn_count += 1;
        self.torn_count
    }

    /// Whether window `by` holds the tab at `(project, branch, tab)`, to tear it off.
    pub fn may_tear_tab(&self, by: Win, (project, branch, at): (usize, usize, usize)) -> bool {
        self.unit(project, branch).and_then(|unit| unit.held(at)) == Some(by)
    }

    /// Whether window `by` holds what `whole` says of the project at `project`, to tear it off:
    /// its tabs always; the project or a worktree of it while it holds that whole, and wasn't
    /// torn off with it.
    pub fn may_tear(&self, by: Win, project: usize, whole: &Whole) -> bool {
        let holder = match whole {
            Whole::Tabs => Some(by),
            Whole::Project => Some(self.project_holder(project)),
            Whole::Checkout(id) => (self.unit_of(id))
                .filter(|(found, _)| *found == project)
                .map(|(found, branch)| self.unit_holder(found, branch)),
        };
        let own = (by.torn()).and_then(|number| self.torn_window(number));
        let torn_with_it = *whole != Whole::Tabs && own.is_some_and(|own| own.whole == *whole);
        holder == Some(by) && !torn_with_it
    }

    /// Whether `holder`, a window holding something, was torn off window `by`, or off a window
    /// torn off it: what it holds comes back to `by`, as "Restore to This Window" there brings it.
    pub fn comes_back_to(&self, by: Win, holder: Win) -> bool {
        holder != by && holder != Win::Main && self.within(holder, by)
    }

    /// Tears the tab at `(project, branch, tab)`, which window `by` holds, off into a window of
    /// its own, which shows it: the window's number, unless there's no such tab or `by` doesn't
    /// hold it.
    pub fn tear_tab(
        &mut self,
        by: Win,
        (project, branch, at): (usize, usize, usize),
    ) -> Option<u64> {
        if !self.may_tear_tab(by, (project, branch, at)) {
            return None;
        }
        let number = self.torn_with(by, project, Whole::Tabs)?;
        let torn = Win::Torn(number);
        self.unit_mut(project, branch)?.hold(at, torn);
        self.select_tab(torn, project, branch, at);
        Some(number)
    }

    /// Whether window `by` holds the loose page known by `key`, to tear it off.
    pub fn may_tear_loose(&self, by: Win, key: u64) -> bool {
        self.loose_holder(key) == Some(by)
    }

    /// Tears the loose page known by `key`, which window `by` holds, off into a window of its own
    /// that lists no project, which shows it: the window's number, unless there's no such page or
    /// `by` doesn't hold it.
    pub fn tear_loose(&mut self, by: Win, key: u64) -> Option<u64> {
        if !self.may_tear_loose(by, key) {
            return None;
        }
        let number = self.torn_for_pages(by);
        self.hold_loose(key, Win::Torn(number), true);
        Some(number)
    }

    /// Opens again, as the app comes back, a window torn off `from` that lists no project, to hold
    /// loose pages: the number it goes by now.
    pub fn reopen_pages_window(&mut self, from: Win) -> u64 {
        self.torn_for_pages(from)
    }

    /// A window torn off `by` from now on that lists no project, to hold loose pages: its number.
    fn torn_for_pages(&mut self, by: Win) -> u64 {
        let number = self.next_torn();
        self.torn.push(Torn {
            number,
            project: None,
            whole: Whole::Tabs,
            from: by,
        });
        number
    }

    /// Tears the project at `project`, which window `by` holds, off into a window of its own, with
    /// every tab on it, those other windows held among them: the window's number, unless there's
    /// no such project or `by` doesn't hold it. The window selects the worktree and shows the tabs
    /// `by` did.
    pub fn tear_project(&mut self, by: Win, project: usize) -> Option<u64> {
        let number = self.torn_with(by, project, Whole::Project)?;
        let torn = Win::Torn(number);
        let held = &mut self.projects[project];
        held.active_branch.set(torn, held.active_branch.get(by));
        for unit in &mut held.branches {
            unit.show_as(by, torn);
        }
        Some(number)
    }

    /// Tears the worktree at `branch` of `project`, which window `by` holds, off into a window of
    /// its own, with every tab on it, those other windows held among them: the window's number,
    /// unless there's no such worktree or `by` doesn't hold it. The window selects it and shows
    /// the tab `by` did.
    pub fn tear_worktree(&mut self, by: Win, (project, branch): (usize, usize)) -> Option<u64> {
        let id = self.unit(project, branch)?.id.clone();
        let number = self.torn_with(by, project, Whole::Checkout(id))?;
        let torn = Win::Torn(number);
        let held = &mut self.projects[project];
        held.active_branch.set(torn, branch);
        held.branches[branch].show_as(by, torn);
        Some(number)
    }

    /// Opens again, as the app comes back, a window torn off `from` that lists the project at
    /// `project` and holds what `whole` says, with every tab on it, now: the number it goes by
    /// now, unless there's no such project or worktree, or `from` doesn't hold it.
    pub fn reopen_torn(&mut self, from: Win, project: usize, whole: Whole) -> Option<u64> {
        self.torn_with(from, project, whole)
    }

    /// A window torn off `by` from now on, listing the project at `project` and holding what
    /// `whole` says with every tab on it: its number, unless there's no such project or worktree
    /// of it, or `by` doesn't hold it or was torn off with it. Torn off whole, the project takes
    /// along the worktrees of it windows held, which hold them no more.
    fn torn_with(&mut self, by: Win, project: usize, whole: Whole) -> Option<u64> {
        let key = self.projects.get(project)?.key.clone();
        if !self.may_tear(by, project, &whole) {
            return None;
        }
        let number = self.next_torn();
        let torn = Win::Torn(number);
        if whole == Whole::Project {
            let lists = |held: &Torn| held.project.as_ref() == Some(&key);
            for held in self.torn.iter_mut().filter(|held| lists(held)) {
                held.whole = Whole::Tabs;
            }
        }
        let taken = |unit: &BranchUnit| match &whole {
            Whole::Tabs => false,
            Whole::Project => true,
            Whole::Checkout(id) => unit.id == *id,
        };
        for unit in (self.projects[project].branches.iter_mut()).filter(|unit| taken(unit)) {
            unit.hold_every(torn);
        }
        self.torn.push(Torn {
            number,
            project: Some(key),
            whole,
            from: by,
        });
        Some(number)
    }

    /// Brings the tab at `(project, branch, tab)` back into window `by`, which shows it: false
    /// when there's no such tab, `by` holds it already, it wasn't torn off `by` nor off a window
    /// torn off `by`, or `by` doesn't show its worktree, another window holding that.
    pub fn restore_tab_to(
        &mut self,
        by: Win,
        (project, branch, at): (usize, usize, usize),
    ) -> bool {
        let Some(held) = self.unit(project, branch).and_then(|unit| unit.held(at)) else {
            return false;
        };
        let shown_by = self.within(by, self.unit_holder(project, branch));
        if held == by || !self.within(held, by) || !shown_by {
            return false;
        }
        let Some(unit) = self.unit_mut(project, branch) else {
            return false;
        };
        unit.hold(at, by);
        self.select_tab(by, project, branch, at);
        true
    }

    /// Brings the loose page known by `key` back into window `by`, which shows it where it lists
    /// it: false when there's no such page, `by` holds it already, or it wasn't torn off `by` nor
    /// off a window torn off `by`.
    pub fn restore_loose_to(&mut self, by: Win, key: u64) -> bool {
        let Some(held) = self.loose_holder(key) else {
            return false;
        };
        if held == by || !self.within(held, by) {
            return false;
        }
        self.hold_loose(key, by, false);
        if let Some(at) = self.loose_at(by, key) {
            self.show_loose(by, at);
        }
        true
    }

    /// Brings the project at `project`, and every tab on it, back into window `by`, which then
    /// shows it; the window that held it holds nothing then, and closes. False when no window
    /// torn off `by`, or off a window torn off it, holds it.
    pub fn restore_project_to(&mut self, by: Win, project: usize) -> bool {
        let Some(number) = self.coming_back(by, self.project_holder(project), &Whole::Project)
        else {
            return false;
        };
        self.give_back(number, by);
        if by == Win::Main {
            self.show_project(project);
        }
        true
    }

    /// Brings the worktree at `(project, branch)`, and every tab on it, back into window `by`,
    /// which selects it; the window that held it holds nothing then, and closes. False when no
    /// window torn off `by`, or off a window torn off it, holds it whole, or `by` doesn't show its
    /// project, another window holding that.
    pub fn restore_worktree_to(&mut self, by: Win, (project, branch): (usize, usize)) -> bool {
        let Some(id) = self.unit(project, branch).map(|unit| unit.id.clone()) else {
            return false;
        };
        if !self.within(by, self.project_holder(project)) {
            return false;
        }
        let holder = self.unit_holder(project, branch);
        let Some(number) = self.coming_back(by, holder, &Whole::Checkout(id)) else {
            return false;
        };
        self.give_back(number, by);
        self.select_branch(by, project, branch);
        true
    }

    /// The number of `holder`, a window torn off `by` or off a window torn off it, that holds
    /// `whole` as its own: what comes back to `by`.
    fn coming_back(&self, by: Win, holder: Win, whole: &Whole) -> Option<u64> {
        let number = holder.torn().filter(|_| self.comes_back_to(by, holder))?;
        (self.torn_window(number)?.whole == *whole).then_some(number)
    }

    /// Everything the window torn off with `number` holds is window `to`'s from now on, where it
    /// was: the window holds nothing.
    fn give_back(&mut self, number: u64, to: Win) {
        let by = Win::Torn(number);
        if let Some(torn) = self.torn.iter_mut().find(|torn| torn.number == number) {
            torn.whole = Whole::Tabs;
        }
        for unit in self
            .projects
            .iter_mut()
            .flat_map(|project| &mut project.branches)
        {
            let held: Vec<usize> = (unit.holders().iter().enumerate())
                .filter_map(|(at, holder)| (*holder == by).then_some(at))
                .collect();
            for at in held {
                unit.hold(at, to);
            }
        }
        self.give_back_loose(by, to);
    }

    /// The window torn off with `number` closed: everything it held is the window's it came from
    /// again, where it was, the windows torn off it are torn off that one from now on, and what it
    /// chose goes with it.
    pub fn forget_window(&mut self, number: u64) {
        let gone = Win::Torn(number);
        let to = self.torn_window(number).map_or(Win::Main, |torn| torn.from);
        self.give_back(number, to);
        self.torn.retain(|torn| torn.number != number);
        for torn in self.torn.iter_mut().filter(|torn| torn.from == gone) {
            torn.from = to;
        }
        self.forget_loose_window(number);
        for project in &mut self.projects {
            project.active_branch.forget(number);
            for unit in &mut project.branches {
                unit.forget(number);
            }
        }
    }
}
