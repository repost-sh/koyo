//! Who drives the agent desktop (`docs/agent-desktop.md` 9): its lease ([`Leased`]), a
//! device's, for the one desktop that agents share. The pill at the tab's bottom says who has it,
//! the same pill a page has.

use gpui_kit::{AnyElement, ClickEvent, Context};

use super::Desk;
use super::view::DeskView;
use crate::browser::control::{Lease, Leased, Mode};
use crate::theme::held::{Held, Said};

impl Leased for Desk {
    fn lease(&self) -> &Lease {
        &self.lease
    }

    fn lease_mut(&mut self) -> &mut Lease {
        &mut self.lease
    }

    fn named(&self) -> &'static str {
        "the agent desktop"
    }
}

impl Desk {
    /// Whether the person holds the desktop: an agent's act is refused then.
    pub fn person_holds(&self) -> bool {
        self.lease.control.person_holds()
    }
}

impl DeskView {
    /// The pill that says who has the desktop while it's contested: an agent using it, with
    /// the person's way to take it; or the person having taken it from an agent, with the
    /// way to give it back.
    pub(super) fn control_bar(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let said = self.desk.read(cx).lease.control.said()?;
        let held = if matches!(said, Said::Watching) {
            let take = cx.listener(|this, _: &ClickEvent, _, cx| {
                (this.desk).update(cx, |desk, cx| desk.person_acts(Mode::Explicit, cx));
            });
            Held { said, id: "desktop-take-control", on_click: Box::new(take) }
        } else {
            let give_back = cx.listener(|this, _: &ClickEvent, _, cx| {
                this.desk.update(cx, Desk::give_back);
            });
            Held { said, id: "desktop-give-back", on_click: Box::new(give_back) }
        };
        Some(crate::theme::held::bar(held))
    }
}
