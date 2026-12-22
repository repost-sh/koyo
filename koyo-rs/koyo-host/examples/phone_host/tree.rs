//! The pane trees of the Mac's app of the phone's tests (`mac.rs`), as its tabs change: a pane
//! split, a new one at an edge of it, and a pane taken out, the other side of its split in its
//! place.

use koyo_app_api::ops::shared::{Axis, Edge, PaneTree};

/// `tree` with `pane` split, `new` at its `edge`, each side half.
pub fn beside(tree: PaneTree, pane: u64, new: u64, edge: Edge) -> PaneTree {
    match tree {
        PaneTree::Pane { pane: at } if at == pane => {
            let (axis, new_first) = match edge {
                Edge::Left => (Axis::Row, true),
                Edge::Right => (Axis::Row, false),
                Edge::Top => (Axis::Column, true),
                Edge::Bottom => (Axis::Column, false),
            };
            let (old, new) = (Box::new(tree), Box::new(PaneTree::Pane { pane: new }));
            let (first, second) = if new_first { (new, old) } else { (old, new) };
            PaneTree::Split {
                axis,
                ratio: 0.5,
                first,
                second,
            }
        }
        PaneTree::Split {
            axis,
            ratio,
            first,
            second,
        } => PaneTree::Split {
            axis,
            ratio,
            first: Box::new(beside(*first, pane, new, edge)),
            second: Box::new(beside(*second, pane, new, edge)),
        },
        other @ PaneTree::Pane { .. } => other,
    }
}

/// `tree` without `pane`, the other side of its split in the split's place; none when `tree` is
/// that pane alone.
pub fn without(tree: PaneTree, pane: u64) -> Option<PaneTree> {
    match tree {
        PaneTree::Pane { pane: at } if at == pane => None,
        PaneTree::Split {
            axis,
            ratio,
            first,
            second,
        } => match (without(*first, pane), without(*second, pane)) {
            (Some(first), Some(second)) => Some(PaneTree::Split {
                axis,
                ratio,
                first: Box::new(first),
                second: Box::new(second),
            }),
            (Some(left), None) | (None, Some(left)) => Some(left),
            (None, None) => None,
        },
        other @ PaneTree::Pane { .. } => Some(other),
    }
}
