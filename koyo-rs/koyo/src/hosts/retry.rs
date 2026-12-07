//! The waits between attempts to reach a host's service (`docs/remote.md` 10.5): a second, then
//! twice as long each time, up to half a minute ([`Backoff`]), and for a member no longer than
//! until the gateway says it connected again ([`Retry`]), when the waits start over. So a host
//! back online has its terminals, its chats and its projects back as the gateway reaches it, not
//! at the end of a wait that grew while it was away.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use futures::channel::oneshot;
use futures::future::{Either, select};
use gpui_kit::{App, AsyncApp};

use super::Hosts;
use crate::place::HostId;

/// How long a client waits between attempts to reach a host's service while it can't: a second,
/// then twice as long each time, up to half a minute.
pub struct Backoff(Duration);

impl Backoff {
    /// The first wait, and the wait before reaching again a service whose connection ended.
    pub const FIRST: Duration = Duration::from_secs(1);
    const LONGEST: Duration = Duration::from_secs(30);

    /// The wait before the next attempt; the one after is longer.
    pub fn next(&mut self) -> Duration {
        let wait = self.0;
        self.0 = (wait * 2).min(Self::LONGEST);
        wait
    }
}

impl Default for Backoff {
    fn default() -> Self {
        Backoff(Self::FIRST)
    }
}

/// A member's word to those who wait to reach it again that the gateway says it connected: each
/// hears every time it came back since it last looked, whether it waits already or comes to
/// wait after.
#[derive(Clone, Default)]
pub(super) struct Wake(Rc<RefCell<Woken>>);

#[derive(Default)]
struct Woken {
    /// How many times it came back.
    times: u64,
    waiting: Vec<oneshot::Sender<()>>,
}

impl Wake {
    /// The gateway says the member connected again.
    pub(super) fn came_back(&self) {
        let mut woken = self.0.borrow_mut();
        woken.times += 1;
        for waiting in woken.waiting.drain(..) {
            waiting.send(()).ok();
        }
    }

    fn times(&self) -> u64 {
        self.0.borrow().times
    }

    /// Hears the next time it comes back; those who stopped waiting are let go of.
    fn next(&self) -> oneshot::Receiver<()> {
        let (tell, told) = oneshot::channel();
        let mut woken = self.0.borrow_mut();
        woken.waiting.retain(|waiting| !waiting.is_canceled());
        woken.waiting.push(tell);
        told
    }
}

/// One client's waits between its attempts to reach a service of a host: made before the first
/// attempt, and waited on after each that failed.
pub struct Retry {
    backoff: Backoff,
    wake: Wake,
    /// How many times the host had come back when the last attempt began.
    seen: u64,
}

impl Retry {
    /// For the attempts on `host` from now on. This machine, and a host no longer known, never
    /// come back: their waits only grow.
    pub fn of(host: &HostId, cx: &App) -> Retry {
        let wake = (Hosts::global(cx).get(host)).map_or_else(Wake::default, super::Host::wake);
        Retry {
            backoff: Backoff::default(),
            seen: wake.times(),
            wake,
        }
    }

    /// Waits before the next attempt: as long as the backoff says, or until the host comes
    /// back, and not at all if it came back while the last attempt was under way.
    pub async fn wait(&mut self, cx: &AsyncApp) {
        let came_back = self.wake.next();
        let woken = self.wake.times() != self.seen || {
            let timer = cx.background_executor().timer(self.backoff.next());
            matches!(select(came_back, timer).await, Either::Left(_))
        };
        if woken {
            self.backoff = Backoff::default();
            self.seen = self.wake.times();
        }
    }
}
