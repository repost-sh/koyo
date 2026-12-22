//! App control: the app's side of `koyo.app.v1`. Its server serves the data folder's control
//! socket while the app runs and the folder is the app's, and its forwarded socket, where the
//! gateway passes the calls of the pool's devices and of the Cloud chats whose window this is
//! (`serve`), and hands each session, call and follow to the UI thread on one channel (`rpc`).
//! There the pipeline checks the caller and its grant, replays or records the call's receipt,
//! asks the person to confirm a destructive call, runs the executor on the window's shell, logs
//! the call and answers. The MCP server over HTTP reaches the same server in-process. The state
//! lives in a global rather than in the shell, as the window may close and open again while the
//! app runs.

mod accounts;
mod activity;
mod auth;
mod caller;
mod confirm;
mod exec;
mod gate;
mod follows;
mod http;
mod pipeline;
mod policy;
mod receipts;
mod rpc;
mod serve;

#[cfg(test)]
pub(crate) mod tests;

use std::collections::HashMap;
use std::time::Duration;

use futures::StreamExt as _;
use futures::channel::mpsc::{UnboundedReceiver, UnboundedSender, unbounded};
use gpui_kit::{App, Global, Subscription};
use koyo_app_api::{CONFIRM_TIMEOUT, ControlError, Introduction, Scope};
use koyo_rpc::serve::Server;

#[cfg(test)]
pub(crate) use activity::{ActivityEntry, ActivityKind, Decision};
pub(crate) use caller::Caller;
pub(crate) use exec::{front_shell, main_shell};
pub use http::state as http_state;
#[cfg(any(test, feature = "visual-check"))]
pub(crate) use policy::ApprovedClient;
#[cfg(test)]
pub(crate) use policy::{activity, set_enabled};
pub use policy::{
    DEFAULT_PORT, PageSize, Policy, allow_denied, denied, pages_open_at, policy, revoke,
    set_client_scopes, set_pages_open_at, set_port,
};

use crate::settings;
use crate::shell::Shell;

/// How long the person's prompts wait, and how long a denial is remembered; tests shorten
/// them.
pub(crate) struct Timeouts {
    /// How long the prompt allowing a client waits for an answer.
    pub approval: Duration,
    /// How long a client the person denied is refused without asking again.
    pub denial_memory: Duration,
    /// How long the prompt confirming a destructive call waits for an answer.
    pub confirm: Duration,
}

impl Default for Timeouts {
    fn default() -> Self {
        Timeouts {
            approval: auth::APPROVAL_TIMEOUT,
            denial_memory: auth::DENIAL_MEMORY,
            confirm: CONFIRM_TIMEOUT,
        }
    }
}

/// How a request is answered: called once, on the UI thread, with the outcome.
pub(crate) type Answer<T> = Box<dyn FnOnce(Result<T, ControlError>) + Send>;

/// What the UI thread is asked by a connection.
pub(crate) enum Request {
    /// A client opens a session: welcome it with its grant, ask the person, or refuse it.
    Open(Box<Hello>),
    /// A session called an operation.
    Call(Box<dyn pipeline::Call>),
    /// A session follows a read.
    Follow(Box<dyn follows::Start>),
    /// A session picks the account in use.
    PickAccount(Box<accounts::Picking>),
    /// The session `session` ended: its follows end, and the consents the person gave it for
    /// their pages.
    Ended { session: u64 },
}

/// A client opening a session: who it says it is, how it reached the app (on the forwarded socket
/// the device the gateway named, and the Cloud chat on that device the call names), and where it's
/// answered.
pub(crate) struct Hello {
    pub introduction: Introduction,
    pub came: caller::Came,
    pub reply: Answer<Welcome>,
}

/// A hello accepted: who calls, its session numbered, what it may do, and what ends the
/// session as it's let go.
#[derive(Debug)]
pub(crate) struct Welcome {
    pub caller: Caller,
    pub grant: Vec<Scope>,
    pub ending: Ending,
}

/// Ends a session as it's let go, the welcome that opened it never taken or its stream gone:
/// the UI thread is told.
#[derive(Debug)]
pub(crate) struct Ending {
    session: u64,
    requests: UnboundedSender<Request>,
}

impl Drop for Ending {
    fn drop(&mut self) {
        let ended = Request::Ended {
            session: self.session,
        };
        let _ = self.requests.unbounded_send(ended);
    }
}

/// What app control keeps while the app runs.
pub(crate) struct Control {
    /// Where connections hand their requests to the UI thread.
    requests: UnboundedSender<Request>,
    /// App control's server.
    server: Server<rpc::Reached>,
    /// Its socket in the data folder, while it listens there.
    listening: Option<serve::Listening>,
    pub(crate) timeouts: Timeouts,
    /// Numbers the sessions, the prompts and the denials, so a late answer finds whether it's
    /// still due.
    next: u64,
    /// Hellos waiting on the prompt allowing their client, by client name.
    approvals: HashMap<String, auth::Approval>,
    /// Clients the person denied lately, with the denial's number.
    denied: HashMap<String, u64>,
    /// Calls waiting on the person's confirmation, one per client.
    confirmations: HashMap<String, confirm::Waiting>,
    receipts: receipts::Receipts,
    activity: activity::Activity,
    hub: follows::Hub,
    /// The MCP server over HTTP, while the policy has it on and its port could be bound.
    http: Option<http::Serving>,
    /// Why the policy's port couldn't be served.
    http_error: Option<String>,
    /// The terminals tests say the daemon runs, as no daemon runs in them.
    #[cfg(test)]
    pub(crate) test_terminals: Vec<koyo_term_control::TerminalRecord>,
    _subscriptions: Vec<Subscription>,
}

impl Global for Control {}

impl Control {
    fn get(cx: &App) -> &Control {
        cx.global::<Control>()
    }

    fn get_mut(cx: &mut App) -> &mut Control {
        cx.global_mut::<Control>()
    }

    /// The next number for a session, a prompt or a denial.
    fn number(cx: &mut App) -> u64 {
        let control = Control::get_mut(cx);
        control.next += 1;
        control.next
    }

    /// Welcomes `caller` with `grant`: its session open from now until the welcome's ending is
    /// let go.
    fn welcome(caller: Caller, grant: Vec<Scope>, cx: &mut App) -> Welcome {
        exec::client_joined(caller.session, cx);
        let ending = Ending {
            session: caller.session,
            requests: Control::get(cx).requests.clone(),
        };
        Welcome {
            caller,
            grant,
            ending,
        }
    }
}

/// Starts app control as the app starts: serves the data folder's control socket whatever
/// the policy says, as the agents in Koyo's terminals call through it either way, and
/// answers what comes in on the UI thread. Another Koyo answering on the same socket
/// leaves this one without app control.
pub fn start(cx: &mut App) {
    let received = match install(cx) {
        Ok(received) => received,
        Err(error) => return log::error!("couldn't start app control's server: {error}"),
    };
    let accepted = Control::get(cx).server.accepted().clone();
    match settings::data_dir().map(|data| serve::listen(data, accepted)) {
        Some(Ok(listening)) => Control::get_mut(cx).listening = Some(listening),
        Some(Err(error)) => log::error!("couldn't serve app control: {error}"),
        None => log::error!("there's no data folder to serve app control in"),
    }
    http::apply(cx);
    let following = settings::observe_app(cx, http::apply);
    Control::get_mut(cx)._subscriptions.push(following);
    cx.spawn(async move |cx| {
        let mut received = received;
        while let Some(request) = received.next().await {
            cx.update(|cx| handle(request, cx));
        }
    })
    .detach();
    cx.on_app_quit(|cx| {
        let control = Control::get_mut(cx);
        control.listening.take();
        control.http.take();
        async {}
    })
    .detach();
}

/// Sets up app control without its socket or its channel's reader: tests hand requests to
/// [`handle`] themselves, as the test scheduler takes no wake-ups from other threads.
#[cfg(test)]
pub(crate) fn start_for_test(cx: &mut App) -> UnboundedReceiver<Request> {
    install(cx).expect("app control's server starts")
}

/// Puts app control's state in place, its server started, following the shell's and the
/// settings' changes for what's followed; the channel's reading end.
fn install(cx: &mut App) -> std::io::Result<UnboundedReceiver<Request>> {
    let (requests, received) = unbounded();
    let serving = requests.clone();
    let server = Server::start(move |reached: &rpc::Reached| rpc::routes(reached, &serving))?;
    let shells = cx.observe_new::<Shell>(|_, _, cx| {
        let observer = cx.observe_self(|shell, cx| {
            follows::shell_changed(cx);
            exec::consents_follow(shell, cx);
        });
        if cx.has_global::<Control>() {
            Control::get_mut(cx).hub.shell_observer = Some(observer);
        }
    });
    let settings = follows::follow_settings(cx);
    cx.set_global(Control {
        requests,
        server,
        listening: None,
        timeouts: Timeouts::default(),
        next: 0,
        approvals: HashMap::new(),
        denied: HashMap::new(),
        confirmations: HashMap::new(),
        receipts: receipts::Receipts::default(),
        activity: activity::Activity::default(),
        hub: follows::Hub::default(),
        http: None,
        http_error: None,
        #[cfg(test)]
        test_terminals: Vec::new(),
        _subscriptions: vec![shells, settings],
    });
    Ok(received)
}

/// Answers one request on the UI thread.
pub(crate) fn handle(request: Request, cx: &mut App) {
    match request {
        Request::Open(hello) => {
            let Hello {
                introduction,
                came,
                reply,
            } = *hello;
            auth::hello(&introduction, came, reply, cx);
        }
        Request::Call(call) => call.call(cx),
        Request::Follow(follow) => follow.start(cx),
        Request::PickAccount(picking) => picking.start(cx),
        Request::Ended { session } => {
            follows::ended(session, cx);
            exec::client_left(session, cx);
        }
    }
}

/// A setting changed, the control policy maybe: with external control off, the hellos of
/// external clients waiting on the person are refused, followers who may no longer read stop
/// being told, and clients that may no longer drive pages lose the person's consent for
/// theirs. A destructive call waiting on the person is checked against the policy again once
/// they've answered.
fn policy_changed(cx: &mut App) {
    if !settings::get(cx).external_control.enabled {
        auth::refuse_all(&ControlError::control_disabled(), cx);
    }
    follows::drop_refused(cx);
    exec::consents_rescope(cx);
}
