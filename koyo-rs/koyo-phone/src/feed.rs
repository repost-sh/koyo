//! The feed: whoever started the phone is handed its [`State`] when it starts, again each time
//! it changes, the home once it took something of every host and again each time it changes
//! (`home`), each worktree's layout before the home it's of, and every other [`Update`] as it
//! comes. Whatever changes the state or what the home is made of nudges the feed; its thread reads
//! the state and the home again and hands each on only when it differs from what it handed last,
//! so each change is handed once however many nudges it made, and the home handed on is kept in
//! the phone's folder. Every update comes from that one thread, in order.

use crossbeam_channel::{Receiver, Sender, bounded, select, unbounded};

use crate::home::{self, Home};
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
    /// Says the state, or what the home is made of, may have changed. A nudge already waiting
    /// covers this one too.
    pub fn changed(&self) {
        let _ = self.nudges.try_send(());
    }

    /// Hands `update` on, after the updates before it.
    pub fn update(&self, update: Update) {
        let _ = self.updates.send(update);
    }
}

/// Hands the state, the home and the updates to `changed` as they come, until the phone stops.
pub fn run(shared: &Shared, mut changed: impl FnMut(&Update)) {
    let mut last: Option<State> = None;
    let mut shown: Option<Home> = None;
    loop {
        select! {
            recv(shared.feed.inbox) -> nudge => {
                if nudge.is_err() {
                    return;
                }
                let state = shared.state();
                let pass = home::pass(shared, &state);
                if last.as_ref() != Some(&state) {
                    let update = Update::State(state);
                    changed(&update);
                    if let Update::State(state) = update {
                        last = Some(state);
                    }
                }
                if let Some(pass) = pass {
                    pass.layouts.iter().for_each(&mut changed);
                    if let Some(home) = pass.home.filter(|home| shown.as_ref() != Some(home)) {
                        let update = Update::Home(Box::new(home));
                        changed(&update);
                        home::keep(shared);
                        if let Update::Home(home) = update {
                            shown = Some(*home);
                        }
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
