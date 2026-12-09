use std::io::{BufRead as _, BufReader, Write as _};
use std::os::unix::net::UnixStream;
use std::process::Command;
use std::sync::{Arc, Mutex};

use gpui_kit::TestAppContext;
use koyo_agent::own::OwnHost;
use koyo_agent::protocol::ids::{ThreadId, Time};
use koyo_agent::protocol::model::{Beside, Status, ThreadSummary};
use koyo_agent::protocol::wire::{HOST_VERSION, PROTOCOL};
use koyo_daemon::DaemonDir;
use serde_json::{Value, json};

use super::UpdateDialog;
use crate::modal;
use crate::quitting::host::hello;
use crate::test_support::{press, repo, scratch, shell_with};
use crate::updates::testing::{Koyo, RELEASE_HOST, koyo, until};
use crate::updates::{self, Shown};

/// A stand-in agent host in a folder of a test's own: it says hello as a host of its version,
/// lists its chats, and stops listening when it's asked to shut down. It runs no agent.
struct Host {
    dir: DaemonDir,
    /// The method of every request it heard, in order.
    asked: Arc<Mutex<Vec<String>>>,
}

/// What a stand-in host of `version`, speaking `protocol`, says and lists.
struct Says {
    protocol: u32,
    version: u32,
    /// Whether its hello says it's busy.
    busy: bool,
    chats: Vec<ThreadSummary>,
}

impl Host {
    fn start(name: &str, says: Says) -> Host {
        let dir = DaemonDir::new(scratch(name), "host");
        let listener = koyo_daemon::bind(&dir.socket()).unwrap();
        let asked = Arc::new(Mutex::new(Vec::new()));
        let (hearing, says, socket) = (asked.clone(), Arc::new(says), dir.socket());
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(stream) = stream else { return };
                let (hearing, says, socket) = (hearing.clone(), says.clone(), socket.clone());
                std::thread::spawn(move || serve(stream, &says, &hearing, &socket));
            }
        });
        Host { dir, asked }
    }

    fn asked(&self) -> Vec<String> {
        self.asked.lock().unwrap().clone()
    }

    fn stopped(&self) -> bool {
        self.asked().iter().any(|method| method == "shutdown")
    }

    fn listens(&self) -> bool {
        koyo_daemon::connect(&self.dir.socket()).is_ok()
    }
}

/// Answers one connection's requests until it ends; a shutdown takes the socket away, so
/// nothing listens there any more.
fn serve(stream: UnixStream, says: &Says, asked: &Mutex<Vec<String>>, socket: &std::path::Path) {
    let mut writer = stream.try_clone().unwrap();
    for line in BufReader::new(stream).lines() {
        let Ok(line) = line else { return };
        let request: Value = serde_json::from_str(&line).unwrap();
        let method = request["method"].as_str().unwrap_or_default().to_owned();
        let result = match method.as_str() {
            "hello" => json!({
                "protocol": says.protocol, "release": "9.0.0", "version": says.version,
                "pid": 4242, "busy": says.busy,
            }),
            "threads.watch" => serde_json::to_value(&says.chats).unwrap(),
            "shutdown" => {
                std::fs::remove_file(socket).unwrap();
                json!({})
            }
            _ => json!({}),
        };
        asked.lock().unwrap().push(method);
        let reply = json!({ "id": request["id"], "result": result });
        if writeln!(writer, "{reply}").is_err() {
            return;
        }
    }
}

fn chat(title: &str, status: Status) -> ThreadSummary {
    ThreadSummary {
        id: ThreadId(format!("chat-{title}")),
        cwd: "/work".into(),
        title: title.into(),
        provider: "claude".into(),
        model: None,
        effort: None,
        fast: false,
        permission: None,
        plan: false,
        brief: None,
        status,
        needs: None,
        beside: Beside {
            subagents: 0,
            tasks: 0,
        },
        queued: 0,
        unread: false,
        tab_open: true,
        updated_at: Time("2026-11-30T09:00:00.000Z".into()),
        said: None,
    }
}

/// A window whose chats talk to a stand-in host that says `says`, and a released Koyo with
/// release 9.0.0 published, which carries agent host [`RELEASE_HOST`].
fn meeting(name: &str, says: Says, cx: &mut TestAppContext) -> (Host, Koyo) {
    let root = repo(name, &[("README.md", "hi\n")]);
    let (_, shell) = shell_with(&[&root], cx);
    let host = Host::start(&format!("{name}-host"), says);
    let never = || Command::new("/nonexistent/koyo-agent-host");
    let own = OwnHost::new(host.dir.clone(), hello(), never).unwrap();
    let chats = shell.read_with(cx, |shell, _| shell.chats().clone());
    chats.update(cx, |chats, cx| chats.use_own(own, cx));
    let koyo = koyo(&format!("{name}-koyo"), true, cx);
    koyo.publish(cx);
    (host, koyo)
}

/// Waits until the question is open: what it asks, says and why.
fn asked(cx: &mut TestAppContext) -> (String, String, String) {
    until("the question when to update", || {
        cx.run_until_parked();
        cx.read(modal::current::<UpdateDialog>).is_some()
    });
    let dialog = cx.read(modal::current::<UpdateDialog>).unwrap();
    cx.read(|cx| {
        let dialog = dialog.read(cx);
        let heading = format!("Update to Koyo {}?", dialog.version);
        (heading, dialog.what_stops().to_string(), dialog.why().to_owned())
    })
}

fn offers(cx: &mut TestAppContext) -> Option<&'static str> {
    cx.read(|cx| match updates::shown(cx) {
        Shown::Offer { act, .. } => Some(act),
        Shown::Quiet(_) | Shown::Working { .. } => None,
    })
}

#[gpui_kit::test]
fn a_host_of_the_releases_version_carries_on_and_nothing_is_asked(cx: &mut TestAppContext) {
    let says = Says {
        protocol: PROTOCOL,
        version: RELEASE_HOST,
        busy: true,
        chats: vec![chat("Fix the build", Status::Working)],
    };
    let (host, koyo) = meeting("update-host-same", says, cx);

    cx.update(updates::act);
    let told = koyo.handed_over(cx);

    assert!(told.ends_with("\n--reopen\n"), "{told}");
    assert!(cx.read(modal::current::<UpdateDialog>).is_none(), "the restart asked");
    assert_eq!(host.asked(), ["hello"], "the host was asked more than its version");
    assert!(host.listens(), "the host of the release's version was stopped");
}

#[gpui_kit::test]
fn a_host_of_another_version_with_nothing_at_work_is_stopped_without_asking(cx: &mut TestAppContext) {
    let says = Says {
        protocol: PROTOCOL,
        version: HOST_VERSION,
        busy: true,
        chats: vec![chat("Done", Status::Idle)],
    };
    let (host, koyo) = meeting("update-host-idle", says, cx);

    cx.update(updates::act);
    let told = koyo.handed_over(cx);
    until("the host to stop", || {
        cx.run_until_parked();
        host.stopped()
    });

    assert!(told.ends_with("\n--reopen\n"), "{told}");
    assert!(cx.read(modal::current::<UpdateDialog>).is_none(), "the restart asked");
    assert!(!host.listens(), "the host still listens");
}

#[gpui_kit::test]
fn a_host_of_another_version_with_a_chat_at_work_asks_and_later_leaves_it_running(cx: &mut TestAppContext) {
    let says = Says {
        protocol: PROTOCOL,
        version: HOST_VERSION,
        busy: true,
        chats: vec![chat("Fix the build", Status::Working), chat("Done", Status::Idle)],
    };
    let (host, koyo) = meeting("update-host-asks", says, cx);

    cx.update(updates::act);

    assert_eq!(
        asked(cx),
        (
            "Update to Koyo 9.0.0?".into(),
            "A chat is still running: Fix the build.".into(),
            "The update brings a new agent host, so it stops.".into()
        )
    );
    assert!(!koyo.told.exists(), "the release was handed over before the person said");
    press(cx.read(modal::window).expect("the question's window"), "escape", cx);
    cx.run_until_parked();

    assert!(cx.read(modal::current::<UpdateDialog>).is_none());
    assert_eq!(offers(cx), Some("Restart to Update"), "Later didn't leave the release staged");
    assert!(!koyo.told.exists(), "Later handed the release over");
    assert!(!host.stopped() && host.listens(), "Later stopped the host");
}

#[gpui_kit::test]
fn update_now_hands_the_release_over_and_stops_the_host(cx: &mut TestAppContext) {
    let says = Says {
        protocol: PROTOCOL,
        version: HOST_VERSION,
        busy: true,
        chats: vec![chat("Docs", Status::Working), chat("Fix the build", Status::Working)],
    };
    let (host, koyo) = meeting("update-host-now", says, cx);
    cx.update(updates::act);
    let (_, what, why) = asked(cx);
    assert_eq!(what, "2 chats are still running: Docs, Fix the build.");
    assert_eq!(why, "The update brings a new agent host, so they stop.");

    let dialog = cx.read(modal::current::<UpdateDialog>).unwrap();
    dialog.update(cx, UpdateDialog::update_now);
    let told = koyo.handed_over(cx);
    until("the host to stop", || {
        cx.run_until_parked();
        host.stopped()
    });

    assert!(told.ends_with("\n--reopen\n"), "{told}");
    assert!(cx.read(modal::current::<UpdateDialog>).is_none(), "the question stayed open");
    assert!(!host.listens(), "the host still listens");
    assert_eq!(cx.read(updates::shown).said().as_ref(), "Restarting into Koyo 9.0.0.");
}

#[gpui_kit::test]
fn a_busy_host_of_another_protocol_asks_without_naming_its_chats(cx: &mut TestAppContext) {
    let says = Says {
        protocol: PROTOCOL + 1,
        version: HOST_VERSION + 2,
        busy: true,
        chats: Vec::new(),
    };
    let (host, _koyo) = meeting("update-host-other-build", says, cx);

    cx.update(updates::act);

    let (_, what, why) = asked(cx);
    assert_eq!(what, "Chats are still running.");
    assert_eq!(why, "The update brings a new agent host, so they stop.");
    assert_eq!(host.asked(), ["hello"], "a host of another protocol was asked for its chats");
}
