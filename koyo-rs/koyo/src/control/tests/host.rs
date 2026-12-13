//! A stand-in agent host, for what a chat's operations ask of one: it answers each request line
//! by its method as the host does, keeps the chat it was asked to make, tells of a kept chat's
//! tab as it changes, and remembers every request, so a test reads what a chat was made with.
//! It runs no agent.

use std::collections::HashMap;
use std::io::{BufRead as _, BufReader, Write as _};
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use gpui_kit::TestAppContext;
use koyo_agent::own::OwnHost;
use koyo_agent::protocol::ids::{ThreadId, Time};
use koyo_agent::protocol::methods::{
    Catalog, ClientKind, CreateParams, HelloParams, Model, TabParams, UpdateParams,
};
use koyo_agent::protocol::model::{Effort, Mode, Thread, ThreadSummary, TitleSource};
use koyo_agent::protocol::wire::{HOST_VERSION, PROTOCOL};
use koyo_app_control::ControlError;
use koyo_daemon::DaemonDir;
use koyo_gateway_control::DeviceId;
use serde_json::{Value, json};

use super::{Caller, Rig, Slot, op, read_shell, send, taken};
use crate::chat::Connection;
use crate::chat::chosen::Settings;
use crate::hosts;

/// The id the stand-in gives the chat it makes.
pub(super) const MADE: &str = "0193a2f0-6c1e-7b3a-9f21-000000000001";
const AT: &str = "2026-11-11T10:00:00.000Z";

/// What the host was asked, request by request, as the stand-in heard it, and the chats it keeps,
/// with what it lists of each.
#[derive(Clone, Default)]
pub(super) struct Heard {
    asked: Arc<Mutex<Vec<Value>>>,
    chats: Arc<Mutex<Chats>>,
    summaries: Arc<Mutex<HashMap<ThreadId, ThreadSummary>>>,
    /// Each watching connection's writing end, which what the host tells of its own goes to.
    writers: Arc<Mutex<Vec<UnixStream>>>,
    /// Whether it tells of each chat it makes, each of an id of its own, as a host does to the
    /// clients that watch.
    tells: bool,
    /// The connections the app dialed back and made window pipes, once it was answered.
    served: Arc<Mutex<Vec<UnixStream>>>,
}

impl Heard {
    /// Has the stand-in keep the chat `summary` lists, set as it says, as the host keeps the
    /// chats it lists.
    pub(super) fn keep(&self, summary: &ThreadSummary) {
        (self.summaries.lock().unwrap()).insert(summary.id.clone(), summary.clone());
        let thread = Thread {
            id: summary.id.clone(),
            cwd: summary.cwd.clone(),
            model: summary.model.clone(),
            effort: summary.effort,
            fast: summary.fast,
            permission: summary.permission,
            plan: summary.plan,
            ..thread_of(blank())
        };
        self.chats.lock().unwrap().insert(thread.id.clone(), thread);
    }

    /// Has the stand-in tell every connection `event`, as a host tells the window that acts of
    /// a pipe wanted.
    pub(super) fn tell(&self, event: &Value) {
        for writer in self.writers.lock().unwrap().iter_mut() {
            let _ = writeln!(writer, "{event}");
        }
    }

    /// The connection the app dialed back for a window pipe, once it has.
    pub(super) fn served(&self) -> Option<UnixStream> {
        self.served.lock().unwrap().pop()
    }

    /// Has the stand-in delete chat `id`, as the person would, telling every connection.
    pub(super) fn remove(&self, id: &str) {
        let id = ThreadId(id.to_owned());
        self.chats.lock().unwrap().remove(&id);
        self.summaries.lock().unwrap().remove(&id);
        let event = json!({ "event": "thread.removed", "params": { "threadId": id } });
        for writer in self.writers.lock().unwrap().iter_mut() {
            let _ = writeln!(writer, "{event}");
        }
    }

    /// The method of every request, in order.
    pub(super) fn methods(&self) -> Vec<String> {
        let heard = self.asked.lock().unwrap();
        (heard.iter())
            .filter_map(|request| request["method"].as_str().map(str::to_owned))
            .collect()
    }

    /// The params of every request of `method`, in order.
    pub(super) fn of(&self, method: &str) -> Vec<Value> {
        let heard = self.asked.lock().unwrap();
        (heard.iter())
            .filter(|request| request["method"] == method)
            .map(|request| request["params"].clone())
            .collect()
    }
}

/// A model of the stand-in's catalog.
fn model(id: &str, runs: &str, label: &str, efforts: &[Effort], auto: bool) -> Model {
    Model {
        id: id.into(),
        name: label.into(),
        label: label.into(),
        runs: Some(runs.into()),
        efforts: efforts.to_vec(),
        fast: id == "opus",
        auto,
    }
}

/// What Claude Code lists for the owner's account: its recommended row runs Fable 5.1, while
/// their settings name `opus`; Koyo's own default mode is left to Claude's, `auto`.
pub(super) fn claude_catalog() -> Catalog {
    let efforts = [
        Effort::Low,
        Effort::Medium,
        Effort::High,
        Effort::Xhigh,
        Effort::Max,
    ];
    Catalog {
        models: vec![
            model("default", "claude-fable-5-1", "Fable 5.1", &efforts, true),
            model("opus", "claude-opus-5-5", "Opus 5.5", &efforts, true),
            model("haiku", "claude-haiku-5-5", "Haiku 5.5", &[], false),
        ],
        commands: Vec::new(),
        default_mode: Some(Mode::Auto),
        default_model: Some("opus".into()),
    }
}

/// Has the shell's chats talk to a stand-in host offering `claude_catalog`, which hears what they
/// ask; its socket is in the test's own scratch folder.
pub(super) fn stand_in(rig: &Rig, cx: &mut TestAppContext) -> Heard {
    let root = rig.worktrees.join(".host");
    let (dir, heard) = serving(&root, false);
    let hello = HelloParams::new(ClientKind::App, env!("CARGO_PKG_VERSION"));
    let never = || Command::new("/nonexistent/koyo-agent-host");
    let own = OwnHost::new(dir, hello, never).unwrap();
    let chats = read_shell(rig, cx, |shell, _| shell.chats().clone());
    chats.update(cx, |chats, cx| {
        chats.use_own(own, cx);
        chats.connect(cx);
    });
    let deadline = Instant::now() + Duration::from_secs(20);
    while chats.read_with(cx, |chats, _| *chats.connection() != Connection::Connected) {
        assert!(
            Instant::now() < deadline,
            "the stand-in host wasn't reached"
        );
        cx.run_until_parked();
        std::thread::park_timeout(Duration::from_millis(5));
    }
    heard
}

/// A stand-in host in `root`, serving each connection on a thread of its own, and what it hears.
fn serving(root: &Path, tells: bool) -> (DaemonDir, Heard) {
    let catalog = claude_catalog();
    std::fs::create_dir_all(root).unwrap();
    let dir = DaemonDir::new(root.to_owned(), "host");
    let listener = koyo_daemon::bind(&dir.socket()).unwrap();
    let heard = Heard {
        tells,
        ..Heard::default()
    };
    let hearing = heard.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(stream) = stream else { return };
            let (hearing, catalog) = (hearing.clone(), catalog.clone());
            std::thread::spawn(move || serve(stream, &hearing, &catalog));
        }
    });
    (dir, heard)
}

/// The member `key`, whose agent host is a stand-in in `root` that tells of the chats it makes,
/// its other services out of reach; and what its host hears.
pub(super) fn member_host(key: DeviceId, root: &Path) -> (hosts::Member, Heard) {
    let (dir, heard) = serving(root, true);
    let socket = dir.socket();
    let member = hosts::Member {
        chats: Box::new(move || koyo_daemon::connect(&socket)),
        ..hosts::Member::unreachable(key, "server")
    };
    (member, heard)
}

/// The chats the stand-in keeps, by id: one it didn't make is made when it's first asked of.
type Chats = HashMap<ThreadId, Thread>;

/// Answers one connection's requests until it ends.
fn serve(stream: UnixStream, heard: &Heard, catalog: &Catalog) {
    let mut writer = stream.try_clone().unwrap();
    for line in BufReader::new(stream).lines() {
        let Ok(line) = line else { return };
        let request: Value = serde_json::from_str(&line).unwrap();
        heard.asked.lock().unwrap().push(request.clone());
        if request["method"] == "pipe.serve" {
            let answered = json!({ "id": request["id"], "result": {} });
            if writeln!(writer, "{answered}").is_ok() {
                heard.served.lock().unwrap().push(writer);
            }
            return;
        }
        if request["method"] == "threads.watch" {
            heard.writers.lock().unwrap().push(writer.try_clone().unwrap());
        }
        if let Some(event) = told(&request, &heard.summaries)
            && writeln!(writer, "{event}").is_err()
        {
            return;
        }
        let result = answer(&request, catalog, &heard.chats, heard.tells);
        if heard.tells
            && request["method"] == "threads.create"
            && let Some(summary) = summary_of(&result)
        {
            let event = json!({ "event": "thread.summary", "params": summary });
            if writeln!(writer, "{event}").is_err() {
                return;
            }
        }
        let reply = json!({ "id": request["id"], "result": result });
        if writeln!(writer, "{reply}").is_err() {
            return;
        }
    }
}

/// What the host tells of a kept chat as `request` changes it, before it answers: its tab, as
/// `threads.tab` opens or closes it.
fn told(request: &Value, summaries: &Mutex<HashMap<ThreadId, ThreadSummary>>) -> Option<Value> {
    if request["method"] != "threads.tab" {
        return None;
    }
    let tab: TabParams = serde_json::from_value(request["params"].clone()).unwrap();
    let mut summaries = summaries.lock().unwrap();
    let summary = summaries.get_mut(&tab.thread_id)?;
    summary.tab_open = tab.open;
    Some(json!({ "event": "thread.summary", "params": summary }))
}

/// What a chat `made` lists as, as a host tells it.
fn summary_of(made: &Value) -> Option<ThreadSummary> {
    let thread: Thread = serde_json::from_value(made.clone()).ok()?;
    Some(super::chats::summary(&thread.id.0, Path::new(&thread.cwd), AT))
}

fn answer(request: &Value, catalog: &Catalog, made: &Mutex<Chats>, own_ids: bool) -> Value {
    let params = request["params"].clone();
    let mut made = made.lock().unwrap();
    match request["method"].as_str().unwrap_or_default() {
        "hello" => json!({
            "protocol": PROTOCOL, "release": env!("CARGO_PKG_VERSION"), "version": HOST_VERSION,
            "pid": 4242, "busy": false,
        }),
        "threads.watch" => json!([]),
        "providers.status" => json!([{
            "provider": "claude", "state": "ready", "executable": null, "version": null,
            "account": null, "message": null,
        }]),
        "catalog" => serde_json::to_value(catalog).unwrap(),
        "threads.create" => {
            let mut thread = thread_of(serde_json::from_value(params).unwrap());
            if own_ids {
                thread.id = ThreadId(format!("{MADE}-{}", made.len()));
            }
            let thread = made.entry(thread.id.clone()).insert_entry(thread);
            serde_json::to_value(thread.get()).unwrap()
        }
        "threads.update" => {
            let change: UpdateParams = serde_json::from_value(params).unwrap();
            let thread = kept(&mut made, change.thread_id);
            if let Some(model) = change.model {
                thread.model = model;
            }
            if let Some(effort) = change.effort {
                thread.effort = effort;
            }
            if let Some(permission) = change.permission {
                thread.permission = permission;
            }
            thread.fast = change.fast.unwrap_or(thread.fast);
            thread.plan = change.plan.unwrap_or(thread.plan);
            serde_json::to_value(&*thread).unwrap()
        }
        "threads.tab" => {
            let tab: TabParams = serde_json::from_value(params).unwrap();
            kept(&mut made, tab.thread_id).tab_open = tab.open;
            json!({})
        }
        "turns.send" => json!({ "runId": "run-1", "delivered": "started" }),
        "threads.open" => {
            let id = ThreadId(params["threadId"].as_str().unwrap().into());
            let thread = kept(&mut made, id);
            json!({ "thread": thread, "runs": [], "items": [], "requests": [] })
        }
        _ => json!({}),
    }
}

/// The chat `id`, made now if the stand-in hasn't one: a test gave it to the app alone.
fn kept(made: &mut Chats, id: ThreadId) -> &mut Thread {
    made.entry(id.clone()).or_insert_with(|| Thread {
        id,
        ..thread_of(blank())
    })
}

/// A chat in `/` that chose nothing.
fn blank() -> CreateParams {
    Settings::default().to_create(Path::new("/"))
}

fn thread_of(params: CreateParams) -> Thread {
    Thread {
        id: ThreadId(MADE.into()),
        cwd: params.cwd,
        title: "A new chat".into(),
        title_source: TitleSource::Seed,
        provider: params.provider.unwrap_or_else(|| "claude".into()),
        model: params.model,
        effort: params.effort,
        fast: params.fast,
        permission: params.permission,
        plan: params.plan,
        session_id: None,
        resume_at: None,
        files_settled_at: None,
        queue_held: false,
        tab_open: false,
        parent: None,
        progress: None,
        created_at: Time(AT.into()),
        updated_at: Time(AT.into()),
        read_at: None,
        seq: 1,
        folders: Vec::new(),
        arrival: None,
        brief: params.brief,
    }
}

/// Makes `caller`'s call of `operation` with `input`, and waits for its answer, which may take
/// the stand-in host's, on threads of its own: the app's loop runs until it's given.
pub(super) fn call_through_host(
    caller: &Caller,
    operation: &str,
    input: Value,
    cx: &mut TestAppContext,
) -> Result<Value, ControlError> {
    let answered = send(caller, None, op(operation, input), cx);
    until_answered(&answered, cx)
}

/// The answer that lands in `answered`, once the stand-in host has done its part.
pub(super) fn until_answered(answered: &Slot<Value>, cx: &mut TestAppContext) -> Result<Value, ControlError> {
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        cx.run_until_parked();
        if let Some(answer) = taken(answered) {
            return answer;
        }
        assert!(Instant::now() < deadline, "the call wasn't answered");
        std::thread::park_timeout(Duration::from_millis(5));
    }
}
