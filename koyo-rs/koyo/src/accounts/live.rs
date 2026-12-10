//! A Claude chat's limits as its account's reading, from a chat on any host: the chat says the
//! account its process was started as, the pool's account in use whose token the gateway there
//! gave it (`AccountLimits::account`), and its windows are that account's reading. It's written
//! to the pool's record of the account's usage, so every device shows the same bars, one write
//! per account each [`LIVE_EVERY`] at most, and none while its limits haven't moved and the last
//! write stands. A chat given no token runs on Claude Code's own login, which is no account of
//! the pool's: its limits are no one's reading. Nothing else reads an account's usage.

use std::time::Duration;

use gpui_kit::{Context, Task};
use koyo_accounts::oauth::LiveLimits;
use koyo_accounts::pool::{Email, PoolUsage, Write};

use super::{Accounts, reading};

/// The least time between two of an account's readings written: a busy chat hears its limits
/// with every response.
const LIVE_EVERY: f64 = 30.;

/// How long a written reading stands while the limits don't move: after it, the next is written
/// though they haven't, so the reading's pace is as of then.
const LIVE_STANDS: f64 = 120.;

/// An account's chats' limits on their way to the pool.
#[derive(Default)]
pub struct Heard {
    /// The newest, waiting for the next write.
    latest: Option<LiveLimits>,
    /// The last written, and when.
    written: Option<LiveLimits>,
    sent_at: Option<f64>,
    /// The wait for the next write.
    flushing: Option<Task<()>>,
}

impl Accounts {
    /// A chat's `limits`, of `account`'s: into the pool at once, or the newest of them
    /// [`LIVE_EVERY`] after the account's last write. Nothing for an account the pool hasn't.
    pub(super) fn heard(&mut self, account: Email, limits: LiveLimits, cx: &mut Context<Self>) {
        let known = self.pool().is_some_and(|pool| pool.accounts.contains_key(&account));
        if !known {
            return;
        }
        let heard = self.heard.entry(account.clone()).or_default();
        let wait = (heard.sent_at).map_or(0., |at| at + LIVE_EVERY - super::now());
        heard.latest = Some(limits);
        if wait <= 0. {
            self.send_heard(&account);
        } else if heard.flushing.is_none() {
            heard.flushing = Some(cx.spawn(async move |this, cx| {
                cx.background_executor()
                    .timer(Duration::from_secs_f64(wait))
                    .await;
                this.update(cx, |accounts, _| accounts.send_heard(&account)).ok();
            }));
        }
    }

    /// Writes the newest of `account`'s chats' limits heard, as its reading now.
    fn send_heard(&mut self, account: &Email) {
        let Some(heard) = self.heard.get_mut(account) else {
            return;
        };
        heard.flushing = None;
        let Some(limits) = heard.latest.take() else {
            return;
        };
        let now = super::now();
        let unmoved =
            (heard.written.as_ref()).is_some_and(|written| !reading::moved(written, &limits));
        if unmoved && heard.sent_at.is_some_and(|at| now - at < LIVE_STANDS) {
            return;
        }
        let Some(usage) = limits.reading(now) else {
            return;
        };
        (heard.written, heard.sent_at) = (Some(limits), Some(now));
        let reading = PoolUsage {
            measured_at: now,
            usage,
        };
        self.record(vec![Write::usage(account, Some(&reading))]);
    }
}
