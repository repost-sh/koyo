//! The feed: whoever started the phone is handed its [`State`] when it starts, again each time
//! it changes, and every other [`Update`] as it comes. Whatever changes the state nudges the
//! feed; its thread reads the state again and hands it on only when it differs from what it
//! handed last, so each change is handed once however many nudges it made. Every update comes
//! from that one thread, in order.

use crossbeam_channel::{Receiver, Sender, bounded, select, unbounded};

use crate::shared::Shared;
use crate::state::State;
use crate::update::Update;

pub struct Feed {
    nudges: Sender<()>,
    inbox: Receiver<()>,
    updates: Sender<Update>,
    waiting: Receiver<Update>,
}

impl Default for Feed {
    fn default() -> Feed {
        let (nudges, inbox) = bounded(1);
        let (updates, waiting) = unbounded();
        Feed {
            nudges,
            inbox,
            updates,
            waiting,
        }
    }
}

impl Feed {
    /// Says the state may have changed. A nudge already waiting covers this one too.
    pub fn changed(&self) {
        let _ = self.nudges.try_send(());
    }

    /// Hands `update` on, after the updates before it.
    pub fn update(&self, update: Update) {
        let _ = self.updates.send(update);
    }
}

/// Hands the state and the updates to `changed` as they come, until the phone stops.
pub fn run(shared: &Shared, mut changed: impl FnMut(&Update)) {
    let mut last: Option<State> = None;
    loop {
        select! {
            recv(shared.feed.inbox) -> nudge => {
                if nudge.is_err() {
                    return;
                }
                let state = shared.state();
                if last.as_ref() != Some(&state) {
                    let update = Update::State(state);
                    changed(&update);
                    if let Update::State(state) = update {
                        last = Some(state);
                    }
                }
            }
            recv(shared.feed.waiting) -> update => match update {
                Ok(update) => changed(&update),
                Err(_) => return,
            },
            recv(shared.stop) -> _ => return,
        }
    }
}
