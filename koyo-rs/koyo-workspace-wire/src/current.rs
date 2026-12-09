//! The pool's one list of a project's worktrees (`docs/hosts.md` 3.2, 6.1, 6.6): each worktree
//! once, on the host its current copy is on. A host lists only the copies current there, never a
//! parked one, but while a move is being settled both hosts may list one: of the copies listed,
//! the one that moved most is current, and of those, the one listed last. A worktree under way
//! from a host that no longer lists it, which its source parks as the move ends, stays where the
//! list showed it until a host lists it, as the host it went to may list it after. The window
//! and the phone each keep a list of their own, the window's holding tabs and the person's order
//! too; both take what goes in it, and where, from here.

use std::collections::HashMap;
use std::collections::hash_map::Entry;

use crate::model::{Worktree, WorktreeId};
use crate::moves::Moving;

/// A copy of a worktree as a host lists it, in the wire's form or a client's own.
pub trait Listed {
    fn id(&self) -> &WorktreeId;
    /// How many moves the worktree had made when this copy was current.
    fn moves(&self) -> u32;
}

impl Listed for Worktree {
    fn id(&self) -> &WorktreeId {
        &self.id
    }

    fn moves(&self) -> u32 {
        self.moves
    }
}

/// A host's listing of a project's worktrees: where, as the caller marks it, the number of the
/// listing among all the caller took in, which a listing taken in later has higher, and the
/// worktrees in the host's order.
#[derive(Debug)]
pub struct Listing<'a, At, W> {
    pub at: At,
    pub taken: u64,
    pub worktrees: &'a [W],
}

/// A worktree as the list showed it last: where, and its move, while it has one.
#[derive(Clone, Copy, Debug)]
pub struct Shown<'a, At> {
    pub id: &'a WorktreeId,
    pub at: At,
    pub moving: Option<&'a Moving>,
}

/// A worktree's place in the list.
#[derive(Debug, PartialEq, Eq)]
pub enum Placed<'a, At, W> {
    /// Where its current copy is, as that host listed it.
    Listed { at: At, worktree: &'a W },
    /// As the list showed it: no listing has it, and it's on a host none came from yet, or
    /// under way.
    Kept { id: &'a WorktreeId, at: At },
}

impl<At: Copy, W> Placed<'_, At, W> {
    fn at(&self) -> At {
        match self {
            Placed::Listed { at, .. } | Placed::Kept { at, .. } => *at,
        }
    }
}

/// What a copy of a worktree ranks by: the moves it has made, then the number of the listing it
/// came in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Rank {
    moves: u32,
    listing: u64,
}

/// A project's worktrees as the list has them, given what each host that holds it listed last,
/// `listings`, where a host not heard from yet has none, and what the list showed, `shown`: each
/// worktree a listing has once, where its current copy is; and of those shown that no listing
/// has, those on a host that has no listing, and those under way. In the order of where each
/// is, those kept before those listed, and each host's in its order.
pub fn one_list<'a, At: Copy + Ord, W: Listed>(
    listings: &[Listing<'a, At, W>],
    shown: impl IntoIterator<Item = Shown<'a, At>>,
) -> Vec<Placed<'a, At, W>> {
    let mut current: HashMap<&WorktreeId, (Rank, usize)> = HashMap::new();
    for (index, listing) in listings.iter().enumerate() {
        for worktree in listing.worktrees {
            let rank = Rank {
                moves: worktree.moves(),
                listing: listing.taken,
            };
            match current.entry(worktree.id()) {
                Entry::Occupied(mut held) => {
                    if rank > held.get().0 {
                        held.insert((rank, index));
                    }
                }
                Entry::Vacant(free) => {
                    free.insert((rank, index));
                }
            }
        }
    }
    let current = &current;
    let heard = |at: At| listings.iter().any(|listing| listing.at == at);
    let kept = (shown.into_iter())
        .filter(|shown| !current.contains_key(shown.id))
        .filter(|shown| !heard(shown.at) || shown.moving.is_some_and(Moving::under_way))
        .map(|shown| Placed::Kept {
            id: shown.id,
            at: shown.at,
        });
    let listed = listings.iter().enumerate().flat_map(|(index, listing)| {
        (listing.worktrees.iter())
            .filter(move |worktree| current.get(worktree.id()).map(|(_, at)| *at) == Some(index))
            .map(move |worktree| Placed::Listed {
                at: listing.at,
                worktree,
            })
    });
    let mut list: Vec<Placed<'a, At, W>> = kept.chain(listed).collect();
    list.sort_by_key(Placed::at);
    list
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use koyo_gateway_wire::DeviceId;

    use super::*;
    use crate::model::Head;
    use crate::moves::MoveState;

    fn worktree(id: &str, moves: u32) -> Worktree {
        Worktree {
            id: WorktreeId(id.to_owned()),
            path: PathBuf::from(format!("/work/{id}")),
            head: Head::Branch(id.to_owned()),
            main: false,
            moves,
            moving: None,
            container: None,
        }
    }

    fn ids<'a>(list: &[Placed<'a, &'a str, Worktree>]) -> Vec<(&'a str, &'a str, bool)> {
        (list.iter())
            .map(|placed| match placed {
                Placed::Listed { at, worktree } => (worktree.id.0.as_str(), *at, true),
                Placed::Kept { id, at } => (id.0.as_str(), *at, false),
            })
            .collect()
    }

    #[test]
    fn the_copy_that_moved_most_is_current_and_of_equal_ones_the_latest_listed() {
        let here = [worktree("feat", 1), worktree("fix", 0)];
        let studio = [worktree("feat", 2), worktree("fix", 0)];
        let listings = [
            Listing { at: "here", taken: 5, worktrees: &here },
            Listing { at: "studio", taken: 1, worktrees: &studio },
        ];
        let list = one_list(&listings, []);
        assert_eq!(
            ids(&list),
            [("fix", "here", true), ("feat", "studio", true)],
            "feat moved more on studio, listed earlier or not; fix as often: the latest listing"
        );
    }

    #[test]
    fn a_worktree_under_way_stays_where_it_was_until_a_host_lists_it() {
        let studio = [worktree("main", 0)];
        let moving = Moving {
            to: DeviceId::from_bytes([2; 32]),
            state: MoveState::Moving { environment: false },
        };
        let waiting = Moving {
            state: MoveState::Waiting { chats: 1 },
            ..moving
        };
        let (fix, docs, gone) = (
            WorktreeId("fix".into()),
            WorktreeId("docs".into()),
            WorktreeId("gone".into()),
        );
        let shown = [
            Shown { id: &fix, at: "here", moving: Some(&moving) },
            Shown { id: &docs, at: "away", moving: None },
            Shown { id: &gone, at: "here", moving: Some(&waiting) },
        ];
        let listings = [
            Listing { at: "here", taken: 3, worktrees: &[] },
            Listing { at: "studio", taken: 4, worktrees: &studio },
        ];
        let list = one_list(&listings, shown);
        assert_eq!(
            ids(&list),
            [("docs", "away", false), ("fix", "here", false), ("main", "studio", true)],
            "under way and parked at its source: kept; a host not heard from: kept; waiting and no \
             longer listed: gone"
        );
        let arrived = [worktree("fix", 1)];
        let listings = [
            Listing { at: "here", taken: 3, worktrees: &[] },
            Listing { at: "studio", taken: 5, worktrees: &arrived },
        ];
        let list = one_list(&listings, [Shown { id: &fix, at: "here", moving: Some(&moving) }]);
        assert_eq!(ids(&list), [("fix", "studio", true)], "listed where it went");
    }
}
