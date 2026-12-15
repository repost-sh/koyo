//! A stand-in agent host for the chats' tests (`koyo_chat_api::stand_in`), in a scratch folder of
//! its own: it answers each call as the test says, after the changes the test has it tell first,
//! tells its clients what the test has it tell them unasked, and remembers what it was asked, in
//! order. It runs no agent, and lists no chat unless the test says.

use std::process::Command;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui_kit::TestAppContext;
use koyo_agent::HOST_VERSION;
use koyo_agent::events::Event;
use koyo_agent::methods::ClientKind;
use koyo_agent::model::ThreadSummary;
use koyo_agent::own::OwnHost;
use koyo_agent::session::Session;
use koyo_chat_api::stand_in::StandIn as Serving;
use koyo_daemon::DaemonDir;
use koyo_gateway_control::DeviceId;

pub(crate) use koyo_chat_api::stand_in::{Call, Reply};

use crate::hosts::Member;
use crate::hosts::over_pipes;
use crate::test_support::scratch;

/// The change the host tells of `summary`.
pub(crate) fn told(summary: &ThreadSummary) -> Event {
    Event::ThreadSummary(summary.clone())
}

/// The release of Koyo the app and its stand-in host came with.
const RELEASE: &str = env!("CARGO_PKG_VERSION");

/// A stand-in host listening in a scratch folder of its own.
pub(crate) struct StandIn {
    pub dir: DaemonDir,
    serving: Serving,
}

impl StandIn {
    /// A stand-in named for `name` that answers as `answer` says. It wrote its build beside its
    /// socket before it listened, as the host does: this one's.
    pub(crate) fn start(
        name: &str,
        answer: impl Fn(&Call) -> Reply + Send + Sync + 'static,
    ) -> StandIn {
        let dir = DaemonDir::new(scratch(name), "host");
        let build = format!("daemon {HOST_VERSION}\nrelease {RELEASE}\n");
        std::fs::write(dir.version(), build).unwrap();
        let listener = koyo_daemon::bind(&dir.socket()).unwrap();
        let serving = Serving::serve(listener, answer).unwrap();
        StandIn { dir, serving }
    }

    /// Tells every client that follows what `event` is of, unasked, as a host tells what changed
    /// on it.
    pub(crate) fn tell(&self, event: Event) {
        self.serving.tell(event);
    }

    /// This machine's host as the stand-in plays it, which is never started.
    pub(crate) fn own(&self) -> OwnHost {
        let never = || Command::new("/nonexistent/koyo-agent-host");
        OwnHost::new(self.dir.clone(), RELEASE, never).unwrap()
    }

    /// A session with the stand-in that only connects to it, as one with another machine's host.
    pub(crate) fn connecting(&self) -> Arc<Session> {
        let socket = self.dir.socket();
        Session::over(
            move || koyo_daemon::connect(&socket),
            ClientKind::App,
            RELEASE,
        )
        .unwrap()
    }

    /// The member `key`, called `name`, whose agent host the stand-in plays, as the gateway
    /// would reach it: its terminals can't be reached.
    pub(crate) fn member(&self, key: DeviceId, name: &str) -> Member {
        let socket = self.dir.socket();
        Member {
            chats: over_pipes(move || koyo_daemon::connect(&socket)),
            ..Member::unreachable(key, name)
        }
    }

    /// The name of every call, in order.
    pub(crate) fn methods(&self) -> Vec<String> {
        self.serving.methods()
    }

    /// The params of every call of `method`, in order.
    pub(crate) fn of(&self, method: &str) -> Vec<serde_json::Value> {
        self.serving.of(method)
    }
}

/// Runs the app until `done` says so, as what it waits on comes from threads of its own, failing
/// after a while.
pub(crate) fn until(
    cx: &mut TestAppContext,
    what: &str,
    done: impl Fn(&mut TestAppContext) -> bool,
) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while !done(cx) {
        assert!(Instant::now() < deadline, "gave up waiting: {what}");
        cx.executor().advance_clock(Duration::from_millis(20));
        cx.run_until_parked();
        std::thread::park_timeout(Duration::from_millis(5));
    }
}
