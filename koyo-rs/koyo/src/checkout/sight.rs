//! Whether a person can see a checkout, which its windows say: it reads its changes while a
//! window seen selects it. Each window says so for itself, by its shell ([`Checkout::show`]), so
//! a checkout selected in two windows is seen while either is.

use std::collections::HashSet;

use gpui_kit::gpui::{App, Context, Entity, EntityId};

use super::Checkout;

/// Why reading the changes waits, if it does; it catches up once nothing does.
#[derive(Default)]
pub(super) struct Waits {
    /// The windows that select the checkout while they're seen, by their shells: reading waits
    /// while there's none.
    pub(super) seen_by: HashSet<EntityId>,
}

impl Waits {
    /// Whether a person can see the checkout: a window they can see selects it.
    pub(super) fn seen(&self) -> bool {
        !self.seen_by.is_empty()
    }
}

impl Checkout {
    /// Changes what reading the changes waits on, and reads them once nothing waits.
    fn change_waits(&mut self, change: impl FnOnce(&mut Waits), cx: &mut Context<Self>) {
        change(&mut self.waits);
        self.read(cx);
    }

    /// Has `this` read its changes while the window of the shell `by` selects it and is seen,
    /// `selected`, or another such window does. It's updated only when that window's say changed.
    pub fn show(this: &Entity<Self>, by: EntityId, selected: bool, cx: &mut App) {
        if this.read(cx).waits.seen_by.contains(&by) == selected {
            return;
        }
        this.update(cx, |checkout, cx| {
            checkout.change_waits(
                |waits| {
                    if selected {
                        waits.seen_by.insert(by);
                    } else {
                        waits.seen_by.remove(&by);
                    }
                },
                cx,
            );
        });
    }
}
