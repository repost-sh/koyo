//! The checkouts, and the tabs and panes, as numbers that change when one comes or goes, so what's
//! made for them knows when some went without gathering them all into sets after every change.
//! Nothing that changes them has to say so: they're changed in too many places for that.

use std::hash::{DefaultHasher, Hash as _, Hasher as _};

use super::{Pane, Spot, Workspace};

impl Workspace {
    /// The checkouts there are, by their hosts and folders, as a number.
    pub fn checkouts_shape(&self) -> u64 {
        let mut shape = DefaultHasher::new();
        for unit in self.projects.iter().flat_map(|project| &project.branches) {
            (unit.host, unit.worktree.path.as_os_str()).hash(&mut shape);
        }
        shape.finish()
    }

    /// The tabs and panes there are, closed tabs among them, with the terminals and chat threads
    /// of the panes, and for a checkout's tab where the checkout is and whether it moves, as a
    /// number: what's made for a pane is made on its checkout's host, in its folder, and a
    /// terminal's tab follows its checkout when it moves (`docs/hosts.md` H2).
    pub fn tabs_shape(&self) -> u64 {
        let mut shape = DefaultHasher::new();
        for visited in self.everywhere() {
            false.hash(&mut shape);
            if let Spot::Checkout(project, branch, _) = visited.spot {
                let unit = &self.projects[project].branches[branch];
                (unit.host, unit.worktree.path.as_os_str(), unit.is_moving()).hash(&mut shape);
            }
            visited.tab.each_pane(&mut |pane| hash_pane(pane, &mut shape));
        }
        for (_, kept) in &self.closed {
            true.hash(&mut shape);
            for pane in kept.panes() {
                hash_pane(pane, &mut shape);
            }
        }
        shape.finish()
    }
}

/// Pane `pane` into `shape`: which it is, the terminals it holds and its chat's thread.
fn hash_pane(pane: &Pane, shape: &mut DefaultHasher) {
    pane.id.hash(shape);
    for terminal in pane.terminals() {
        terminal.hash(shape);
    }
    pane.chat().hash(shape);
}

#[cfg(test)]
mod tests;
