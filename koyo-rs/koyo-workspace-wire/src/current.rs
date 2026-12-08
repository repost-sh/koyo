//! Which copy of a worktree is current (`docs/hosts.md` 3.2): a host lists only the copies
//! current there, never a parked one, but while a move is being settled both hosts may list one.
//! Of the copies listed, the one that moved most is current, and of those, the one listed last.
//! The window and the phone each group the pool's projects by key and worktrees by id in a list
//! of their own, the window's holding tabs and the person's order too; both take where each
//! worktree is by this rule.

use std::collections::HashMap;
use std::collections::hash_map::Entry;

use crate::model::WorktreeId;

/// What a copy of a worktree ranks by: the moves it has made, then the number of the listing it
/// came in, which a listing taken in later has higher.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Rank {
    pub moves: u32,
    pub listing: u64,
}

/// Where each worktree among `copies` is current: of the copies of each, given by its id with its
/// rank and where it is, the one ranked highest.
pub fn current<'a, At>(
    copies: impl IntoIterator<Item = (&'a WorktreeId, Rank, At)>,
) -> HashMap<&'a WorktreeId, At> {
    let mut best: HashMap<&WorktreeId, (Rank, At)> = HashMap::new();
    for (id, rank, at) in copies {
        match best.entry(id) {
            Entry::Occupied(mut held) => {
                if rank > held.get().0 {
                    held.insert((rank, at));
                }
            }
            Entry::Vacant(free) => {
                free.insert((rank, at));
            }
        }
    }
    best.into_iter().map(|(id, (_, at))| (id, at)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rank(moves: u32, listing: u64) -> Rank {
        Rank { moves, listing }
    }

    #[test]
    fn the_copy_that_moved_most_is_current_and_of_equal_ones_the_latest_listed() {
        let (feat, fix) = (WorktreeId("feat".into()), WorktreeId("fix".into()));
        let copies = [
            (&feat, rank(2, 1), "studio"),
            (&feat, rank(1, 5), "here"),
            (&fix, rank(0, 1), "here"),
            (&fix, rank(0, 3), "studio"),
        ];
        let current = current(copies);
        assert_eq!(current[&feat], "studio", "it moved more there, listed earlier or not");
        assert_eq!(current[&fix], "studio", "as many moves: the latest listing");
    }
}
