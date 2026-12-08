//! A chat's limits, of this Mac's or a host's, as the account in use's reading
//! (`docs/claude-accounts.md` 4, `docs/hosts.md` 5.2): into the switcher's store, one write each
//! [`LIVE_EVERY`] at most and none while they haven't moved and the last write stands; then into
//! the pool, as the switcher took them, or, for an account in use Koyo doesn't keep on this Mac,
//! laid over the pool's last reading of it.

use std::time::Duration;

use gpui_kit::{Context, Task};
use koyo_accounts::pool::{self, live_reading, reading_record};
use koyo_accounts::switcher::LiveLimits;
use koyo_accounts::usage_store::UsageEntry;

use super::{Accounts, Job, reading};

/// The least time between two chats' limits taken into the store: each is a locked, synced
/// write, and a busy chat hears them with every response.
const LIVE_EVERY: f64 = 30.;

/// How long a written reading of a chat's limits stands while they don't move: inside the
/// usage store's 180 s freshness floor, so the active account isn't fetched for want of one.
const LIVE_STANDS: f64 = 120.;

/// Chats' limits on their way to the store, one write each [`LIVE_EVERY`] at most, and none
/// while they haven't moved and the last write stands.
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
    /// A chat's limits, of this Mac's or a host's, for the account in use: into the store at
    /// once, or the newest of them [`LIVE_EVERY`] after the last write. With no account in use,
    /// nothing.
    pub(super) fn heard(&mut self, limits: LiveLimits, cx: &mut Context<Self>) {
        if self.view.in_use().is_none() {
            return;
        }
        let Some(heard) = self
            .running
            .as_mut()
            .map(|running| &mut running.service.heard)
        else {
            return;
        };
        let wait = heard
            .sent_at
            .map_or(0., |at| at + LIVE_EVERY - super::now());
        heard.latest = Some(limits);
        if wait <= 0. {
            self.send_heard(cx);
        } else if heard.flushing.is_none() {
            heard.flushing = Some(cx.spawn(async move |this, cx| {
                cx.background_executor()
                    .timer(Duration::from_secs_f64(wait))
                    .await;
                this.update(cx, Accounts::send_heard).ok();
            }));
        }
    }

    /// Writes the newest of the chats' limits heard.
    fn send_heard(&mut self, cx: &mut Context<Self>) {
        let Some(heard) = self
            .running
            .as_mut()
            .map(|running| &mut running.service.heard)
        else {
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
        (heard.written, heard.sent_at) = (Some(limits), Some(now));
        self.ask(Job::Live(limits), cx);
    }

    /// Records in the pool the account in use's reading after a chat's limits: `entry`, as the
    /// switcher took them, or `limits` the switcher didn't take, as it doesn't keep that account,
    /// laid over the pool's last reading of it. Nothing until the gateway gave the readings whole.
    pub(super) fn record_heard(&self, entry: Option<&UsageEntry>, limits: Option<&LiveLimits>) {
        let Some(pool) = self.pool.as_ref().filter(|pool| pool.holds(&[pool::USAGE])) else {
            return;
        };
        let Some(name) = (self.view.in_use())
            .and_then(|row| row.key.as_ref())
            .map(pool::AccountKey::name)
        else {
            return;
        };
        let write = match (entry, limits) {
            (Some(entry), _) => reading_record(&name, entry, &pool.view),
            (None, Some(limits)) => live_reading(limits, pool.view.usage.get(&name), super::now())
                .map(|reading| pool::Write {
                    kind: pool::USAGE,
                    name,
                    value: Some(reading.encode()),
                }),
            (None, None) => None,
        };
        self.record(write.into_iter().collect());
    }
}
