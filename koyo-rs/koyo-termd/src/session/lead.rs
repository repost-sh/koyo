//! Who leads a terminal's size and theme (`docs/remote.md` 6.3, D13): of the clients attached
//! in control, the one last typed on, else the one attached first. A second device attaching
//! doesn't resize the terminal; typing on it takes the size and the theme, and its leaving gives
//! them back. Input that only reports what a view did (a focus change, a wheel turn) isn't
//! typing, and a client that writes without attaching, as a relay's `Send` does, never leads.

use std::cmp::Reverse;

use koyo_term_control::{AttachMode, EventKind, Size};

use super::cmd::Attached;
use super::{Session, engine_size, pty};

impl Session {
    /// The client that leads, of those attached in control.
    fn lead(&self) -> Option<&Attached> {
        (self.clients.values())
            .filter(|attached| attached.mode == AttachMode::Control)
            .max_by_key(|attached| (attached.typed, Reverse(attached.since)))
    }

    /// The next stamp, for an attach or a keystroke, later than every one before.
    pub(super) fn stamp(&mut self) -> u64 {
        self.stamps += 1;
        self.stamps
    }

    /// Client `client_id` typed into the terminal: it leads from now on.
    pub(super) fn typed_on(&mut self, client_id: u32) {
        let stamp = self.stamp();
        if let Some(attached) = self.clients.get_mut(&client_id) {
            attached.typed = Some(stamp);
            self.follow_lead();
        }
    }

    /// Takes the lead's size and theme, after the clients attached changed or one typed.
    pub(super) fn follow_lead(&mut self) {
        self.settle_size(false);
        self.follow_theme();
    }

    /// Takes the lead's theme, when it said one and it isn't the terminal's already.
    pub(super) fn follow_theme(&mut self) {
        let theme = self.lead().and_then(|attached| attached.client.theme());
        if let Some(theme) = theme
            && *self.live.theme.lock() != Some(theme)
        {
            self.set_theme(theme);
        }
    }

    /// Sizes the terminal: its pin while one is set, else the lead's size; observers never
    /// size it. The pty and the engine take the size, and every client is told when it
    /// changed, or when `announce`, as a pin set or gone is news even at the same size.
    pub(super) fn settle_size(&mut self, announce: bool) {
        let lead = self.lead().and_then(|attached| attached.size);
        let size = match &self.record.pinned {
            Some(pinned) => {
                let cell = lead.unwrap_or(self.record.size);
                Size {
                    cols: pinned.cols,
                    rows: pinned.rows,
                    cell_width_px: cell.cell_width_px,
                    cell_height_px: cell.cell_height_px,
                }
            }
            None => lead.unwrap_or(self.record.size),
        };
        let changed = size != self.record.size && size.cols != 0 && size.rows != 0;
        if changed {
            if let Some(pty) = &self.pty
                && let Err(error) = pty.master.resize(pty::pty_size(size))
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
        self.publish(true);
        let event = EventKind::Size {
            size: self.record.size,
            pinned: self.record.pinned.clone(),
        };
        self.daemon.broadcast(&self.record.handle, &event);
    }
}
