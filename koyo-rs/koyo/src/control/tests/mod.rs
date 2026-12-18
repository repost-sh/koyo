//! App control, driven as its clients drive it, headless: requests handed to the pipeline on
//! the UI thread as the socket's connections hand them, the person's answers simulated, and
//! the window's shell looked at after. Timers are the test clock's, so a two-minute prompt
//! times out when the test says.

mod accounts;
mod activity;
mod agents_apart;
mod approval;
mod beside;
mod chat_modes;
mod chat_set;
mod chats;
mod closing_chats;
mod devices;
mod heard;
mod host;
mod pages;
mod panes;
mod persons;
mod persons_asked;
mod persons_ends;
mod pipeline;
mod projects;
mod settings;
mod served;
mod shown;
mod tabs;
mod undo;
mod viewport;
mod worktree_files;
mod worktrees;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures::channel::mpsc::UnboundedReceiver;
use gpui_kit::{AnyWindowHandle, App, Entity, TestAppContext};
use koyo_app_api::{ClientInfo, Command, ControlError, Introduction, RequestId, Scope};
use serde::Serialize;
use serde_json::Value;

use super::caller::Came;
use super::exec::Run;
use super::pipeline::Pending;
use super::{
    Answer, ApprovedClient, Caller, Control, Hello, Request, Timeouts, Welcome, handle,
};
use crate::place::{HostId, Seat};
use crate::settings::BranchPrefix;
use crate::shell::Shell;
use crate::test_support::{scratch, shell_with};

/// How long the prompt allowing a client waits in these tests.
const APPROVAL: Duration = Duration::from_secs(5);
/// How long a denial is remembered in these tests.
const DENIAL: Duration = Duration::from_secs(20);
/// How long the prompt confirming a destructive call waits in these tests.
const CONFIRM: Duration = Duration::from_secs(5);

/// A window under app control: the window, its shell, the channel's reading end the socket's
/// connections and in-process clients hand their requests to, and the folder new worktrees
/// go in.
pub(crate) struct Rig {
    pub(crate) window: AnyWindowHandle,
    pub(crate) shell: Entity<Shell>,
    requests: UnboundedReceiver<Request>,
    worktrees: PathBuf,
}

/// The shell over `roots`, as this machine's service lists them, under app control, without its
/// socket: the prompts' times
/// shortened, new worktrees named without a prefix in a scratch folder of `name`'s.
pub(crate) fn controlled(name: &str, roots: &[&Path], cx: &mut TestAppContext) -> Rig {
    let requests = cx.update(super::start_for_test);
    let worktrees = scratch(&format!("{name}-worktrees"));
    let (window, shell) = shell_with(&[], cx);
    crate::workspace_service::stand_in::serve_here(name, roots, &worktrees, cx);
    crate::workspace_service::stand_in::listed_by_service(&shell, cx);
    shell.update(cx, |shell, cx| {
        shell.shared.update(cx, |shared, _| {
            let last = (roots.last())
                .and_then(|root| shared.workspace.project_at(&Seat::here(*root)));
            shared.workspace.select_project(last);
        });
    });
    cx.update(|cx| {
        Control::get_mut(cx).timeouts = Timeouts {
            approval: APPROVAL,
            denial_memory: DENIAL,
            confirm: CONFIRM,
        };
        crate::settings::update(cx, |settings| settings.branch_prefix = BranchPrefix::None);
    });
    cx.run_until_parked();
    Rig {
        window,
        shell,
        requests,
        worktrees,
    }
}

/// An agent in Koyo terminal `handle`, in a session of its own.
pub(crate) fn terminal(handle: &str) -> Caller {
    let caller = Caller {
        terminal: Some(handle.into()),
        ..external("koyo app")
    };
    connected(caller)
}

/// The agent of Koyo chat `id`, as Koyo's MCP server in its session says hello, in a session
/// of its own.
fn chat(id: &str) -> Caller {
    let caller = Caller {
        chat: Some(id.into()),
        ..external("claude-code")
    };
    connected(caller)
}

/// An external client called `name`, in a session of its own.
fn external(name: &str) -> Caller {
    connected(Caller {
        client: ClientInfo {
            name: name.into(),
            version: "test".into(),
        },
        terminal: None,
        chat: None,
        in_cli_chat: false,
        worktree: None,
        cwd: None,
        host: HostId::This,
        session: 0,
        device: None,
    })
}

/// The person on the device of the pool whose key is `key`, in hex, in a session of its own.
fn device(key: &str) -> Caller {
    let caller = Caller {
        device: Some(key.into()),
        ..external("iPhone")
    };
    connected(caller)
}

/// `caller` in the session its name gives it: the same for the same name, as a client's is
/// while it stays connected, which its calls open (`hand`).
fn connected(caller: Caller) -> Caller {
    use std::hash::{Hash as _, Hasher as _};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    caller.key().hash(&mut hasher);
    Caller {
        session: hasher.finish() >> 1,
        ..caller
    }
}

/// Who `caller` says it is as it opens its session.
fn introduction_of(caller: &Caller) -> Introduction {
    Introduction {
        client: caller.client.clone(),
        terminal: caller.terminal.clone(),
        chat: caller.chat.clone(),
        worktree: None,
        cwd: None,
        pid: 1,
    }
}

/// Where an answer lands once it's given.
pub(crate) type Slot<T> = Arc<Mutex<Option<Result<T, ControlError>>>>;

fn slot<T: Send + 'static>() -> (Slot<T>, Answer<T>) {
    let slot: Slot<T> = Arc::new(Mutex::new(None));
    let landing = Arc::clone(&slot);
    (
        slot,
        Box::new(move |result| *landing.lock().unwrap() = Some(result)),
    )
}

/// The answer in `slot`, once given.
pub(crate) fn taken<T>(slot: &Slot<T>) -> Option<Result<T, ControlError>> {
    slot.lock().unwrap().take()
}

/// Says `caller`'s hello, answered or not yet.
fn send_hello(caller: &Caller, cx: &mut TestAppContext) -> Slot<Welcome> {
    let (answered, reply) = slot();
    let introduction = introduction_of(caller);
    let came = caller.device.clone().map_or(Came::Here, Came::Device);
    let opening = Request::Open(Box::new(Hello {
        introduction,
        came,
        reply,
    }));
    cx.update(|cx| handle(opening, cx));
    answered
}

/// Says `caller`'s hello and waits for what's pending: its answer.
fn hello(caller: &Caller, cx: &mut TestAppContext) -> Result<Welcome, ControlError> {
    let answered = send_hello(caller, cx);
    cx.run_until_parked();
    taken(&answered).expect("the hello is answered")
}

/// Hands the UI thread `caller`'s call of `Op` with `input`, answered through `reply`, its
/// session open as a welcomed one is.
fn hand<Op: Run>(
    caller: &Caller,
    request_id: Option<&str>,
    input: Op::Input,
    reply: Answer<Op::Output>,
    cx: &mut TestAppContext,
) {
    let session = caller.session;
    cx.update(|cx| super::exec::client_joined(session, cx));
    let pending = Pending::<Op> {
        caller: caller.clone(),
        request_id: request_id.map(|id| RequestId::parse(id).unwrap()),
        input,
        reply,
    };
    cx.update(|cx| handle(Request::Call(Box::new(pending)), cx));
}

/// `reply`, taking an output as an agent reads it, as JSON.
fn as_json<T: Serialize + 'static>(reply: Answer<Value>) -> Answer<T> {
    Box::new(move |result: Result<T, ControlError>| {
        reply(result.map(|output| serde_json::to_value(output).unwrap()));
    })
}

/// Makes `caller`'s call of the operation `command` names, as an agent's JSON gives it,
/// answered as JSON, or not yet.
macro_rules! sends {
    ($($field:ident $server:ident::{$service:ident, $make:ident} {
        $($variant:ident => $op:ty, $method:ident($request:ident, $response:ident),)+
    })+) => {
        pub(crate) fn send(
            caller: &Caller,
            request_id: Option<&str>,
            command: Command,
            cx: &mut TestAppContext,
        ) -> Slot<Value> {
            let (answered, reply) = slot();
            match command {
                $($(Command::$variant(input) => {
                    hand::<$op>(caller, request_id, input, as_json(reply), cx);
                })+)+
            }
            answered
        }
    };
}

koyo_app_api::with_operations!(sends);

/// Makes `caller`'s call of `operation` with `input`, and waits for what's pending: its
/// answer.
pub(crate) fn call(
    caller: &Caller,
    operation: &str,
    input: Value,
    cx: &mut TestAppContext,
) -> Result<Value, ControlError> {
    let answered = send(caller, None, op(operation, input), cx);
    cx.run_until_parked();
    taken(&answered).expect("the call is answered")
}

/// The call of `operation` with `input`.
pub(crate) fn op(operation: &str, input: Value) -> Command {
    Command::parse(operation, input).unwrap()
}

/// Turns external control on with client `name` allowed `scopes`, as the person would in
/// Settings.
fn allow(name: &str, scopes: &[Scope], cx: &mut TestAppContext) {
    let client = ApprovedClient {
        name: name.into(),
        scopes: scopes.to_vec(),
        approved_at: 0,
        last_used: None,
    };
    cx.update(|cx| {
        crate::settings::update(cx, |settings| {
            settings.external_control.enabled = true;
            settings.external_control.clients.push(client);
        });
    });
}

/// The activity log, newest first.
fn activity(cx: &TestAppContext) -> Vec<super::ActivityEntry> {
    cx.read(|cx| super::activity(cx).cloned().collect())
}

/// Reads `read` off the shell.
fn read_shell<R>(rig: &Rig, cx: &TestAppContext, read: impl FnOnce(&Shell, &App) -> R) -> R {
    cx.read(|cx| read(rig.shell.read(cx), cx))
}

/// The path of the worktree a call's output names.
fn path_of(value: &Value) -> PathBuf {
    PathBuf::from(value.as_str().expect("a path"))
}
