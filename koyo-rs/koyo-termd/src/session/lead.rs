//! Who leads a terminal's size and theme: the view last focused or typed into. Leaving
//! (detaching) keeps the departed leader's size and theme until another view focuses or types
//! into the terminal, or a view of the same device attaches again. Unfocused attaches never steal
//! lead; input that only reports what a view did (a focus change, a wheel turn) isn't typing, and
//! a client that writes without attaching, as a relay's `Send` does, never leads.

use koyo_rpc::Caller;
use koyo_term_control::{ClientKind, EventKind, Size};

use super::cmd::Attached;
use super::{Session, engine_size};

/// Stable identity of a device and client kind across reconnects.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Owner {
    caller: Caller,
    kind: ClientKind,
}

impl Owner {
    fn of(attached: &Attached) -> Self {
        Self {
            caller: attached.client.caller.clone(),
            kind: attached.client.hello.kind,
        }
    }
}

/// Who currently leads the terminal's size and theme.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) enum Lead {
    /// No view has ever attached to this terminal yet.
    #[default]
    Never,
    /// The attached view on this lane leads right now.
    View(u64),
    /// A view of `owner` led and has since detached; its `size` stays until another view
    /// focuses or types into the terminal, or a view of `owner` attaches again.
    Kept { owner: Owner, size: Option<Size> },
}

impl Session {
    /// The currently attached view that leads, if one does.
    fn lead_view(&self) -> Option<&Attached> {
        let Lead::View(lane) = self.lead else {
            return None;
        };
        self.views.get(&lane)
    }

    /// Updates who leads after `lane` attached: a view takes lead when it asked to lead
    /// (focused), when no view has ever led yet, or when it belongs to the same device whose
    /// departed view's size was kept across a disconnect.
    pub(super) fn attached_view(&mut self, lane: u64, lead: bool) {
        let Some(attached) = self.views.get(&lane) else {
            return;
        };
        let claims = lead
            || match &self.lead {
                Lead::Never => true,
                Lead::Kept { owner, .. } => *owner == Owner::of(attached),
                Lead::View(_) => false,
            };
        if claims {
            self.lead = Lead::View(lane);
            self.follow_lead();
        }
    }

    /// Keeps the departed leader's size and theme when `lane` detaches, rather than snapping back
    /// to another unfocused view.
    pub(super) fn detached_view(&mut self, lane: u64, attached: &Attached) {
        if self.lead == Lead::View(lane) {
            self.lead = Lead::Kept {
                owner: Owner::of(attached),
                size: attached.size,
            };
            self.settle_size(false);
        }
    }

    /// The view on `lane` was focused or typed into: it leads from now on.
    pub(super) fn take_lead(&mut self, lane: u64) {
        if self.lead == Lead::View(lane) || !self.views.contains_key(&lane) {
            return;
        }
        self.lead = Lead::View(lane);
        self.follow_lead();
    }

    /// Takes the lead's size and theme, after a view attached, focused, or typed.
    pub(super) fn follow_lead(&mut self) {
        self.settle_size(false);
        self.follow_theme();
    }

    /// Takes the lead's theme, when it said one and it isn't the terminal's already.
    pub(super) fn follow_theme(&mut self) {
        let theme = self.lead_view().and_then(|attached| attached.client.theme());
        if let Some(theme) = theme
            && *self.live.theme.lock() != Some(theme)
        {
            self.set_theme(theme);
        }
    }

    /// Sizes the terminal: its pin while one is set, else the lead's size (or the departed
    /// leader's kept size). The pty and the engine take the size, and
    /// every client is told when it changed or when `announce`, as a pin set or gone is news
    /// even at the same size.
    pub(super) fn settle_size(&mut self, announce: bool) {
        let lead_view = self.lead_view();
        let lead_size = match &self.lead {
            Lead::View(_) => lead_view.and_then(|attached| attached.size),
            Lead::Kept { size, .. } => *size,
            Lead::Never => None,
        };
        let size = match &self.record.pinned {
            Some(pinned) => {
                let cell = lead_size.unwrap_or(self.record.size);
                Size {
                    cols: pinned.cols,
                    rows: pinned.rows,
                    cell_width_px: cell.cell_width_px,
                    cell_height_px: cell.cell_height_px,
                }
            }
            None => lead_size.unwrap_or(self.record.size),
        };
        let changed = size != self.record.size && size.cols != 0 && size.rows != 0;
        if changed {
            if let Some(pty) = &self.pty
                && let Err(error) = pty.resize(size)
            {
                log::warn!("{}: couldn't resize the pty: {error}", self.record.handle);
            }
            if let Err(error) = self.engine.resize(engine_size(size)) {
                log::warn!(
                    "{}: couldn't resize the engine: {error}",
                    self.record.handle
                );
            }
            self.record.size = size;
        }
        if !changed && !announce {
            return;
        }
        let event = EventKind::Size {
            size: self.record.size,
            pinned: self.record.pinned.clone(),
        };
        self.tell(&event, true);
    }
}
