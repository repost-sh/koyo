//! The app's session, with this machine's host or with one it only connects to: against a
//! stand-in host for what a real one can't be made to do on cue (another build, a change told
//! before an answer), and against the compiled host on the fake provider for the whole of a turn,
//! a killed host included.

#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "a test fails loudly at the step that broke"
)]

#[path = "support/clients.rs"]
mod clients;
mod support;

use std::process::Command;
use std::time::{Duration, Instant};

use clients::{connecting, never_starting, real};
use futures::StreamExt as _;
use futures::channel::mpsc::{TryRecvError, UnboundedReceiver};
use futures::executor::block_on;
use koyo_agent::HOST_VERSION;
use koyo_agent::client::{self, ClientError};
use koyo_agent::events::{Event, HostNotice};
use koyo_agent::ids::{MessageId, ThreadId};
use koyo_agent::methods::{
    ClientKind, CreateParams, Delivery, Empty, GetHostStatus, OpenParams, Preferences, SendParams,
    TabParams, ThreadParams, ThreadsCreate, ThreadsRead, ThreadsTab, TurnsSend,
};
use koyo_agent::model::{ItemBody, NoticeLevel, Prompt, RunStatus};
use koyo_agent::replica::Replica;
use koyo_agent::session::Notice;
use koyo_chat_api::stand_in::Reply;
use koyo_daemon::DaemonDir;
use serde_json::json;
use support::{HOST_RELEASE, done, scratch, stand_in, stand_in_of};

fn read_params() -> ThreadParams {
    ThreadParams {
        thread_id: ThreadId("0193a2f0-6c1e-7b3a-9f21-4d5e6f708192".into()),
    }
}

/// A new chat in `cwd`, as the app makes one, on the host's first provider.
fn create(cwd: &str) -> CreateParams {
    CreateParams {
        cwd: cwd.into(),
        provider: None,
        model: None,
        effort: None,
        fast: false,
        permission: None,
        plan: false,
        context_window: None,
        brief: None,
        additional_directories: Vec::new(),
        agent: None,
    }
}

fn send(thread_id: ThreadId, text: &str) -> SendParams {
    SendParams {
        thread_id,
        prompt: Prompt {
            message_id: MessageId::fresh(),
            text: text.into(),
            attachments: Vec::new(),
        },
        delivery: Delivery::Auto,
    }
}

/// Takes in what the host says of a thread until `done` says so, failing after a while.
fn follow(
    inbox: &mut UnboundedReceiver<Notice>,
    replica: &mut Replica,
    done: impl Fn(&Replica) -> bool,
) {
    let limit = Instant::now() + Duration::from_secs(20);
    while !done(replica) {
        assert!(Instant::now() < limit, "gave up waiting: {replica:#?}");
        match inbox.try_recv() {
            Ok(Notice::Event(event)) => match *event {
                Event::ThreadChanged(changed) => replica.apply(*changed),
                Event::ItemAppended(appended) => assert!(replica.append(&appended)),
                _ => {}
            },
            Ok(Notice::Answered(_)) => {}
            Ok(Notice::Disconnected) => panic!("disconnected while following a turn"),
            Err(TryRecvError::Closed) => panic!("the notices ended"),
            Err(TryRecvError::Empty) => std::thread::park_timeout(Duration::from_millis(1)),
        }
    }
}

fn answer(replica: &Replica) -> Option<String> {
    replica.items.iter().find_map(|item| match &item.body {
        ItemBody::AssistantText(text) => Some(text.text.clone()),
        _ => None,
    })
}

fn settled(replica: &Replica) -> bool {
    replica
        .runs
        .iter()
        .any(|run| run.status == RunStatus::Completed)
}

/// Sends the host in `dir` a signal.
fn signal_host(dir: &DaemonDir, signal: &str) {
    let client = client::connect_if_running(dir, ClientKind::Test, support::RELEASE).unwrap();
    let pid = client.unwrap().call::<GetHostStatus>(Empty {}).unwrap().pid;
    (Command::new("kill")
        .args([signal, &pid.to_string()])
        .status())
    .unwrap();
}

/// Waits for the next `Disconnected`, skipping events.
fn disconnected(inbox: &mut UnboundedReceiver<Notice>) {
    block_on(async {
        while let Some(notice) = inbox.next().await {
            if matches!(notice, Notice::Disconnected) {
                return;
            }
        }
        panic!("the notices ended before the disconnection");
    });
}

#[test]
fn a_turn_runs_end_to_end_and_a_killed_host_comes_back_with_what_it_kept() {
    let dir = scratch();
    let own = real(&dir);
    let session = own.session();
    let mut inbox = session.subscribe();

    let thread = block_on(session.ordered::<ThreadsCreate>(create("/work/koyo"))).unwrap();
    assert_eq!(thread.provider, "fake");
    assert!(client::has_store(&dir));
    let id = thread.id;
    let open = OpenParams {
        thread_id: id.clone(),
        since_seq: None,
    };
    let mut replica = Replica::new(session.open_thread(&open).unwrap());
    block_on(session.ordered::<TurnsSend>(send(id.clone(), "Is it on?"))).unwrap();
    follow(&mut inbox, &mut replica, settled);
    assert_eq!(answer(&replica).as_deref(), Some("You said: Is it on?"));

    signal_host(&dir, "-9");
    disconnected(&mut inbox);

    let listed = session.follow_threads().unwrap();
    assert!(listed.iter().any(|summary| summary.id == id));
    let reopen = OpenParams {
        thread_id: id.clone(),
        since_seq: Some(replica.seq()),
    };
    replica.catch_up(session.open_thread(&reopen).unwrap());
    block_on(session.ordered::<TurnsSend>(send(id, "And now?"))).unwrap();
    let said = |replica: &Replica| {
        replica.items.iter().any(|item| {
            matches!(&item.body, ItemBody::AssistantText(text) if text.text == "You said: And now?")
        })
    };
    follow(&mut inbox, &mut replica, said);

    own.stop_for_good().unwrap();
}

/// Blocks every signal on this thread, as on the app's background threads, which are GCD's.
fn block_signals() {
    // SAFETY: the set is initialised by `sigfillset` before it's read.
    unsafe {
        let mut all = std::mem::zeroed::<libc::sigset_t>();
        libc::sigfillset(&raw mut all);
        libc::pthread_sigmask(libc::SIG_SETMASK, &raw const all, std::ptr::null_mut());
    }
}

#[test]
fn a_host_started_from_a_thread_with_signals_blocked_still_stops_on_a_signal() {
    let dir = scratch();
    let own = real(&dir);
    block_signals();
    own.session().follow_threads().unwrap();
    signal_host(&dir, "-TERM");
    let limit = Instant::now() + Duration::from_secs(5);
    while koyo_daemon::connect(&dir.socket()).is_ok() {
        assert!(Instant::now() < limit, "the host didn't stop on SIGTERM");
        std::thread::park_timeout(Duration::from_millis(20));
    }
}

#[test]
fn what_is_asked_in_order_reaches_the_host_in_order_though_nobody_awaits_it() {
    let dir = scratch();
    let host = stand_in(&dir, done);
    let session = connecting(&dir);
    let answers: Vec<_> = (0..8)
        .map(|index| {
            session.ordered::<ThreadsRead>(ThreadParams {
                thread_id: ThreadId(format!("t{index}")),
            })
        })
        .collect();
    for answer in answers {
        block_on(answer).unwrap();
    }
    let asked: Vec<_> = (host.of("MarkThreadRead").iter())
        .map(|params| params["threadId"].clone())
        .collect();
    let expected: Vec<_> = (0..8).map(|index| json!(format!("t{index}"))).collect();
    assert_eq!(asked, expected);
}

/// The person's preferences as a client keeps them, and as the host is told them.
fn preferences() -> (Preferences, serde_json::Value) {
    let preferences = Preferences {
        koyo_tools: true,
        progress: true,
        ..Preferences::default()
    };
    let told = serde_json::to_value(&preferences).unwrap();
    (preferences, told)
}

#[test]
fn a_connection_tells_the_host_the_persons_preferences_before_what_made_it() {
    let dir = scratch();
    let (preferences, told) = preferences();
    let host = stand_in(&dir, done);
    let session = connecting(&dir);
    assert!(session.set_preferences(preferences).is_none());
    session.request::<ThreadsRead>(&read_params()).unwrap();
    assert_eq!(host.methods(), ["SetPreferences", "MarkThreadRead"]);
    assert_eq!(host.of("SetPreferences"), [told]);
}

#[test]
fn preferences_changed_on_an_open_connection_are_told_after_what_was_asked_before() {
    let dir = scratch();
    let (preferences, told) = preferences();
    let host = stand_in(&dir, done);
    let session = connecting(&dir);
    session.request::<ThreadsRead>(&read_params()).unwrap();
    let read = session.ordered::<ThreadsRead>(read_params());
    let told_now = session.set_preferences(preferences).unwrap();
    block_on(read).unwrap();
    block_on(told_now).unwrap();
    assert_eq!(
        host.methods(),
        ["MarkThreadRead", "MarkThreadRead", "SetPreferences"]
    );
    assert_eq!(host.of("SetPreferences"), [told]);
}

#[test]
fn this_machines_host_reads_the_machines_settings_on_every_connection_before_the_preferences() {
    let dir = scratch();
    let (preferences, _) = preferences();
    let host = stand_in(&dir, done);
    let own = never_starting(&dir);
    assert!(own.reload_machine().is_none());
    assert!(own.session().set_preferences(preferences).is_none());
    own.session()
        .request::<ThreadsRead>(&read_params())
        .unwrap();
    block_on(own.reload_machine().unwrap()).unwrap();
    assert_eq!(
        host.methods(),
        [
            "ReloadMachine",
            "SetPreferences",
            "MarkThreadRead",
            "ReloadMachine"
        ]
    );
}

#[test]
fn this_machines_host_stopped_for_good_is_started_and_reached_no_more() {
    let dir = scratch();
    let host = stand_in(&dir, done);
    let own = never_starting(&dir);
    own.session()
        .request::<ThreadsRead>(&read_params())
        .unwrap();

    own.stop_for_good().unwrap();
    assert!(koyo_daemon::connect(&dir.socket()).is_err());

    let after = own.session().request::<ThreadsRead>(&read_params());
    assert!(matches!(after, Err(ClientError::Closed)), "{after:?}");
    assert_eq!(
        host.methods(),
        ["ReloadMachine", "MarkThreadRead", "Shutdown"]
    );
}

fn notice(message: &str) -> Event {
    Event::HostNotice(HostNotice {
        level: NoticeLevel::Info,
        message: message.to_owned(),
    })
}

#[test]
fn a_marked_answer_is_heard_behind_the_changes_the_host_told_before_it() {
    let dir = scratch();
    let host = stand_in(&dir, |call| Reply {
        events: if call.method == "SetThreadTab" {
            vec![notice("before the answer")]
        } else {
            Vec::new()
        },
        result: Ok(json!({})),
    });
    let session = connecting(&dir);
    session.follow_threads().unwrap();
    let mut inbox = session.subscribe();

    let tab = TabParams {
        thread_id: read_params().thread_id,
        open: true,
    };
    let (mark, answer) = session.ordered_marked::<ThreadsTab>(tab);
    block_on(answer).unwrap();
    host.stop();

    block_on(async {
        let first = inbox.next().await;
        assert!(
            matches!(&first, Some(Notice::Event(event)) if **event == notice("before the answer")),
            "{first:?}"
        );
        let answered = inbox.next().await;
        assert!(
            matches!(answered, Some(Notice::Answered(heard)) if heard == mark),
            "{answered:?}"
        );
        assert!(matches!(inbox.next().await, Some(Notice::Disconnected)));
    });
}

#[test]
fn a_host_of_another_build_that_is_idle_is_replaced_without_asking() {
    let dir = scratch();
    let old = stand_in_of(&dir, HOST_VERSION + 1, done);
    let own = real(&dir);
    let listed = own.session().follow_threads().unwrap();
    assert!(listed.is_empty());
    assert_eq!(old.methods(), ["GetHostStatus", "Shutdown"]);
    own.stop_for_good().unwrap();
}

#[test]
fn a_host_of_another_build_that_is_busy_waits_for_the_person() {
    let dir = scratch();
    let host = stand_in_of(&dir, HOST_VERSION + 1, |call| match call.method {
        "GetHostStatus" => Reply::of(json!({
            "release": HOST_RELEASE, "version": HOST_VERSION + 1, "pid": 4242, "busy": true,
        })),
        _ => done(call),
    });
    let own = never_starting(&dir);
    let refused = own.session().request::<ThreadsRead>(&read_params());
    assert!(
        matches!(refused, Err(ClientError::OtherBuild)),
        "{refused:?}"
    );

    own.replace().unwrap();
    assert!(koyo_daemon::connect(&dir.socket()).is_err());
    assert_eq!(host.methods(), ["GetHostStatus", "Shutdown"]);
}

#[test]
fn word_of_a_connection_ending_comes_before_anything_from_the_next() {
    let dir = scratch();
    let first = stand_in(&dir, done);
    let session = connecting(&dir);
    let mut inbox = session.subscribe();
    session.follow_threads().unwrap();
    first.stop();

    let second = stand_in(&dir, done);
    session.follow_threads().unwrap();
    second.tell(notice("the second connection"));

    block_on(async {
        assert!(matches!(inbox.next().await, Some(Notice::Disconnected)));
        match inbox.next().await {
            Some(Notice::Event(event)) => {
                assert_eq!(*event, notice("the second connection"));
            }
            other => panic!("expected the second connection's event: {other:?}"),
        }
    });
}
