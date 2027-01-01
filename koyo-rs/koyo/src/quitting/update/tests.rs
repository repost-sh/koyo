use std::io::Write as _;
use std::process::Command;

use gpui_kit::TestAppContext;
use koyo_agent::HOST_VERSION;
use koyo_agent::ids::{ThreadId, Time};
use koyo_agent::model::{Beside, Status, ThreadSummary};
use koyo_agent::own::OwnHost;
use koyo_chat_api::stand_in::{Reply, StandIn};
use koyo_daemon::DaemonDir;
use serde_json::json;

use super::UpdateDialog;
use crate::modal;
use crate::quitting::host::RELEASE;
use crate::test_support::{press, repo, scratch, shell_with};
use crate::updates::testing::{Koyo, RELEASE_HOST, koyo, until};
use crate::updates::{self, Shown};

/// A stand-in agent host in a folder of a test's own, which wrote its build beside its socket as
/// the host does: it says how it stands and lists its chats, and stops listening when it's asked
/// to shut down (`koyo_chat_api::stand_in`). Or one of a build that speaks another wire, which
/// can't be asked anything. It runs no agent.
struct Host {
    dir: DaemonDir,
    serving: Option<StandIn>,
}

/// What a stand-in host of `version` says and lists.
struct Says {
    version: u32,
    /// Whether it says it's busy.
    busy: bool,
    chats: Vec<ThreadSummary>,
}

impl Host {
    fn start(name: &str, says: Says) -> Host {
        let dir = Host::of_build(name, says.version);
        let listener = koyo_daemon::bind(&dir.socket()).unwrap();
        let serving = StandIn::serve(listener, move |call| match call.method {
            "GetHostStatus" => Reply::of(json!({
                "release": "9.0.0", "version": says.version, "pid": 4242, "busy": says.busy,
            })),
            "FollowThreads" => Reply::of(serde_json::to_value(&says.chats).unwrap()),
            _ => Reply::of(json!({})),
        });
        Host {
            dir,
            serving: Some(serving.unwrap()),
        }
    }

    /// A host of the build `version` that speaks another wire: each connection is told it can't
    /// be read, in a line, and ended.
    fn speaking_another_wire(name: &str, version: u32) -> Host {
        let dir = Host::of_build(name, version);
        let listener = koyo_daemon::bind(&dir.socket()).unwrap();
        std::thread::spawn(move || {
            for mut stream in listener.incoming().flatten() {
                let unread =
                    json!({ "id": null, "error": { "code": "bad_request", "message": "?" } });
                let _ = writeln!(stream, "{unread}");
            }
        });
        Host { dir, serving: None }
    }

    /// The folder of a host of the build `version`, which it wrote there.
    fn of_build(name: &str, version: u32) -> DaemonDir {
        let dir = DaemonDir::new(scratch(name), "host");
        std::fs::write(dir.version(), format!("daemon {version}\nrelease 9.0.0\n")).unwrap();
        dir
    }

    /// The name of every call it was asked, in order.
    fn asked(&self) -> Vec<String> {
        (self.serving.as_ref()).map_or_else(Vec::new, StandIn::methods)
    }

    fn stopped(&self) -> bool {
        self.asked().iter().any(|method| method == "Shutdown")
    }

    fn listens(&self) -> bool {
        koyo_daemon::connect(&self.dir.socket()).is_ok()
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
        context_window: None,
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
    let host = Host::start(&format!("{name}-host"), says);
    meeting_host(name, host, cx)
}

/// A window whose chats talk to `host`, and a released Koyo as [`meeting`] has it.
fn meeting_host(name: &str, host: Host, cx: &mut TestAppContext) -> (Host, Koyo) {
    let root = repo(name, &[("README.md", "hi\n")]);
    let (_, shell) = shell_with(&[&root], cx);
    let never = || Command::new("/nonexistent/koyo-agent-host");
    let own = OwnHost::new(host.dir.clone(), RELEASE, never).unwrap();
    let chats = shell.read_with(cx, |shell, cx| shell.shared.read(cx).chats().clone());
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
        version: RELEASE_HOST,
        busy: true,
        chats: vec![chat("Fix the build", Status::Working)],
    };
    let (host, koyo) = meeting("update-host-same", says, cx);

    cx.update(updates::act);
    let told = koyo.handed_over(cx);

    assert!(told.ends_with("\n--reopen\n"), "{told}");
    assert!(
        cx.read(modal::current::<UpdateDialog>).is_none(),
        "the restart asked"
    );
    assert!(
        host.asked().is_empty(),
        "the host was asked more than its build"
    );
    assert!(
        host.listens(),
        "the host of the release's version was stopped"
    );
}

#[gpui_kit::test]
fn a_host_of_another_version_with_nothing_at_work_is_stopped_without_asking(cx: &mut TestAppContext) {
    let says = Says {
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
    assert_eq!(cx.read(updates::shown).said(), "Restarting into Koyo 9.0.0.");
}

#[gpui_kit::test]
fn a_host_that_speaks_another_wire_asks_without_naming_its_chats(cx: &mut TestAppContext) {
    let host = Host::speaking_another_wire("update-host-other-build-host", HOST_VERSION + 2);
    let (host, _koyo) = meeting_host("update-host-other-build", host, cx);

    cx.update(updates::act);

    let (_, what, why) = asked(cx);
    assert_eq!(what, "Chats are still running.");
    assert_eq!(why, "The update brings a new agent host, so they stop.");
    assert!(host.listens(), "a host that can't be asked was stopped");
}
