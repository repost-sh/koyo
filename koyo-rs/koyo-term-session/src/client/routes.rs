//! Where what the session hears of each terminal goes: to every view of it, each of which reads
//! its terminal's output on a stream of its own.

use std::collections::HashMap;

use crossbeam_channel::Sender;
use koyo_term_api::Handle;

use super::Stream;

#[derive(Default)]
pub(super) struct Routes {
    views: HashMap<Handle, Vec<(u64, Sender<Stream>)>>,
}

impl Routes {
    /// View `view` of `handle`, which hears what the session hears of it on `tx`.
    pub(super) fn show(&mut self, handle: &Handle, view: u64, tx: Sender<Stream>) {
        self.views.entry(handle.clone()).or_default().push((view, tx));
    }

    /// Tells every view of `handle` what the session heard of it.
    pub(super) fn route(&mut self, handle: &Handle, said: &Stream) {
        if let Some(views) = self.views.get_mut(handle) {
            views.retain(|(_, tx)| tx.send(said.clone()).is_ok());
        }
    }

    /// View `view` of `handle` hears no more of it.
    pub(super) fn release(&mut self, handle: &Handle, view: u64) {
        if let Some(views) = self.views.get_mut(handle) {
            views.retain(|(shown, _)| *shown != view);
            if views.is_empty() {
                self.views.remove(handle);
            }
        }
    }

    /// The session ended: every view must attach again.
    pub(super) fn disconnected(&mut self) {
        for (_, views) in self.views.drain() {
            for (_, tx) in views {
                let _ = tx.send(Stream::Disconnected);
            }
        }
    }
}
