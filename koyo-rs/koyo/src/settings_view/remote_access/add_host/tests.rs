//! Add Server over SSH's terminal in its daemon: one the sheet lets go of before its daemon
//! answered the open is closed there as the answer comes, so none is left running unseen. And
//! Cloud on the server the command's code admitted, whether it joined the pool with it or was in
//! it already, as the app follows it from the server's workspace service: prepared again once the
//! server answers, where it isn't ready; said as it changes, its firewall's lines copied, and Try
//! Again asked of the server.

use gpui_kit::{AnyWindowHandle, AppContext as _, Entity, TestAppContext, VisualTestContext};
use koyo_gateway_control::{Admitted, CodeId, DeviceId, Listening, Snapshot};
use koyo_term_control::Program;
use koyo_term_session::test_host::Host;
use koyo_workspace_control::{Check, Readiness, Request, Step, Unready};

use super::closing::Closing;
use super::{AddHost, open};
use crate::accounts::tests::pool::{given_back, pool_on};
use crate::accounts::tests::{USAGE, two_kept, usage};
use crate::accounts::{self, TestEnv};
use crate::settings_view::remote_access::pairing::Pairing;
use crate::checklist::{Line, Mark};
use crate::hosts::{self, Hosts, Member};
use crate::modal;
use crate::place::HostId;
use crate::remote_access::enrolment::{self, Stage};
use crate::remote_access::stand_in::{self, address, alone, member, this_mac};
use crate::remote_access::took;
use crate::shell::Shell;
use crate::test_support::shell_on;
use crate::workspace_service;
use crate::workspace_service::stand_in::{StandIn, cloud, keeping, until};

#[gpui_kit::test]
fn a_terminal_the_sheet_let_go_of_before_its_daemon_answered_is_closed_there(
    cx: &mut TestAppContext,
) {
    let (window, _shell, home) = shell_on("add-host-let-go", cx);
    let (daemon, _) = Host::new("");
    daemon.hold_opens();
    let device = DeviceId::from_bytes([5; 32]);
    let buildbox = Member {
        terminals: Box::new(daemon.connector()),
        ..Member::unreachable(device, "buildbox")
    };
    cx.update(|cx| hosts::set_members(cx, vec![buildbox]));
    cx.update_window(window, |_, window, cx| open(window, cx)).unwrap();
    let sheet = cx.read(modal::current::<AddHost>).unwrap();
    let over = cx.read(modal::window).unwrap();
    let client = cx.read(|cx| {
        let host = Hosts::global(cx).get(&HostId::Member(device)).unwrap();
        host.terminals().unwrap().clone()
    });
    (cx.update_window(over, |_, window, cx| {
        sheet.update(cx, |sheet, cx| {
            sheet.show(client, enrolment::terminal(Program::Shell, home), window, cx);
        });
    }))
    .unwrap();
    let opens = daemon.opens();
    until(cx, "the open at its daemon", |_| !opens.is_empty());

    let left = sheet.downgrade();
    drop(sheet);
    cx.update(modal::close);
    until(cx, "the sheet let go of", |_| left.upgrade().is_none());
    daemon.let_opens();
    until(cx, "the open answered", |_| daemon.opened().len() == 1);
    until(cx, "its terminal closed", |_| daemon.terminals().is_empty());
}

/// What the sheet says, and whether it's done, as its stage and Cloud on the server the code
/// admitted say.
fn shown(sheet: &Entity<AddHost>, cx: &TestAppContext) -> (Vec<Line>, bool) {
    cx.read(|cx| {
        let sheet = sheet.read(cx);
        let cloud = sheet.cloud(cx);
        (sheet.stage.lines(cloud), sheet.stage.done(cloud))
    })
}

/// A step of the line above it, marked as `mark` says.
fn step(mark: Mark, words: &str) -> Line {
    Line {
        step: true,
        ..Line::marked(mark, words)
    }
}

/// What the sheet says while Cloud on buildbox isn't ready, before any step, as `why` says, the
/// server having `joined` the pool just now or not.
fn unready(joined: bool, why: &str) -> Vec<Line> {
    let joined = joined.then(|| Line::marked(Mark::Done, "buildbox joined your devices"));
    let preparation = Line::marked(Mark::Failed, "Preparing buildbox for Cloud");
    (joined.into_iter()).chain([preparation, Line::said(why)]).collect()
}

/// The gateway's feed shows `snapshot`.
fn take(snapshot: &Snapshot, cx: &mut TestAppContext) {
    cx.update(|cx| took(Some(snapshot), cx));
}

/// Add Server's sheet over a window called `name`, its server buildbox, the pool's device
/// `key`, whose workspace service is a stand-in, Cloud there not ready as Incus doesn't answer,
/// as after an earlier Add Server; and buildbox admitted by the code the command carries, as
/// after Add, which it `joined` the pool with, or was in the pool already, as a server added again
/// is; then asked about itself, as the sheet asks it, once the app followed Cloud there as
/// `readiness` says. What keeps the window, the sheet, the stand-in, and the feed's snapshot
/// with the admission.
fn admitted(
    (name, key): (&str, u8),
    joined: bool,
    readiness: Option<Readiness>,
    cx: &mut TestAppContext,
) -> ((AnyWindowHandle, Entity<Shell>), Entity<AddHost>, StandIn, Snapshot) {
    let (window, shell, _) = shell_on(name, cx);
    let buildbox = member(key, "buildbox", true, None);
    let device = buildbox.device;
    let (server, workspace) = StandIn::serve(keeping(&[]));
    let reached = Member {
        workspace,
        ..Member::unreachable(device, "buildbox")
    };
    cx.update(|cx| hosts::set_members(cx, vec![reached]));
    cx.update_window(window, |_, window, cx| open(window, cx)).unwrap();
    let sheet = cx.read(modal::current::<AddHost>).unwrap();
    let host = HostId::Member(device);
    let followed = |cx: &mut TestAppContext| {
        cx.read(|cx| workspace_service::cloud(&host, cx).map(|cloud| cloud.readiness.clone()))
    };
    until(cx, "Cloud on buildbox followed", |cx| followed(cx).is_some());
    if let Some(readiness) = readiness {
        server.tell_cloud(cloud(readiness.clone()));
        until(cx, "Cloud on buildbox as told", |cx| followed(cx) == Some(readiness.clone()));
    }
    let pool = stand_in::snapshot(Listening::At(vec![address()]), vec![this_mac(), buildbox]);
    let before = if joined { alone() } else { pool.clone() };
    take(&before, cx);
    let code = CodeId::new().unwrap();
    sheet.update(cx, |sheet, _| sheet.stage = Stage::started("felipe@buildbox", code, true));
    let admitted = Snapshot {
        admitted: vec![Admitted { code, device, joined }],
        ..pool
    };
    take(&admitted, cx);
    ((window, shell), sheet, server, admitted)
}

/// How many times the stand-in `server` was asked to prepare for Cloud again.
fn prepares(server: &StandIn) -> usize {
    (server.asked().iter())
        .filter(|asked| **asked == Request::PrepareCloud)
        .count()
}

/// The sheet says Cloud on the server the code admitted as the server's workspace service says it:
/// why it isn't ready, as it first answers, and has it prepare again once it answered, as the
/// script may just have repaired it; the lines that let its containers through a firewall,
/// which Copy copies, and Try Again, which asks the server to prepare it again; then where the
/// preparation is, and ready for Cloud, which is done.
#[gpui_kit::test]
fn the_sheet_follows_cloud_on_the_server_that_joined_and_try_again_prepares_it_again(
    cx: &mut TestAppContext,
) {
    let (_window, sheet, server, fed) = admitted(("add-server-cloud", 1), true, None, cx);
    let no_incus = "Incus doesn't answer on buildbox. Run Add Server over SSH again to set it up.";
    until(cx, "why it isn't ready, once the server answered", |cx| {
        shown(&sheet, cx) == (unready(true, no_incus), false)
    });
    until(cx, "the server asked to prepare again, as it answered", |_| prepares(&server) == 1);

    server.tell_cloud(cloud(Readiness::NotReady {
        reason: Unready::NoNetwork {
            bridge: "koyobr0".to_owned(),
            failed: Check::Name,
        },
        done: Vec::new(),
        failed: Some(Step::Network),
    }));
    let cut_off = "Koyo's containers on buildbox get no network: something drops their requests \
                   to buildbox on koyobr0, as a firewall does. Let them through, then choose Try \
                   Again.";
    let joined = Line::marked(Mark::Done, "buildbox joined your devices");
    let says = vec![
        joined.clone(),
        Line::marked(Mark::Failed, "Preparing buildbox for Cloud"),
        step(Mark::Failed, "Checking that containers get a network"),
        Line::said(cut_off),
    ];
    until(cx, "its containers cut off", |cx| shown(&sheet, cx) == (says.clone(), false));
    sheet.update(cx, AddHost::copy_rules);
    let copied = cx.read_from_clipboard().and_then(|copied| copied.text());
    assert_eq!(
        copied.as_deref(),
        Some(
            "iifname \"koyobr0\" udp dport { 53, 67, 547 } accept\n\
             iifname \"koyobr0\" tcp dport 53 accept"
        )
    );
    sheet.update(cx, AddHost::try_again);
    until(cx, "the server asked to prepare again, by Try Again", |_| prepares(&server) == 2);

    server.tell_cloud(cloud(Readiness::Preparing {
        done: vec![Step::Network],
        step: Some(Step::Base),
    }));
    let preparing = vec![
        joined,
        Line::marked(Mark::Working, "Preparing buildbox for Cloud"),
        step(Mark::Done, "Checking that containers get a network"),
        step(Mark::Working, "Building the base image"),
    ];
    until(cx, "where the preparation is", |cx| shown(&sheet, cx) == (preparing.clone(), false));
    server.tell_cloud(cloud(Readiness::Ready));
    until(cx, "ready for Cloud, and done", |cx| {
        let ready = Line::marked(Mark::Done, "buildbox is ready for Cloud.");
        shown(&sheet, cx) == (vec![ready], true)
    });
    let host = HostId::Member(fed.admitted[0].device);
    assert!(
        prepares(&server) == 2 && !cx.read(|cx| workspace_service::trying(&host, cx)),
        "prepared again once of itself, as the server answered, and once by Try Again"
    );
}

/// A server the code admits, whether it joins the pool with it or was in it already, as one
/// added again is, is asked about itself and has Cloud there, not ready, prepared again once,
/// however often the feed says the admission; the sheet says how Cloud stands as it changes, and
/// that the server joined only when it did.
#[gpui_kit::test]
fn a_server_the_code_admits_is_prepared_again_once_whether_it_joined_or_was_in_the_pool(
    cx: &mut TestAppContext,
) {
    let no_incus = "Incus doesn't answer on buildbox. Run Add Server over SSH again to set it up.";
    for (at, joined) in [(("add-server-joined", 5), true), (("add-server-again", 6), false)] {
        let (_window, sheet, server, fed) = admitted(at, joined, None, cx);
        until(cx, "why it isn't ready, once the server answered", |cx| {
            shown(&sheet, cx) == (unready(joined, no_incus), false)
        });
        until(cx, "the server asked to prepare again, as it answered", |_| prepares(&server) == 1);
        take(&fed, cx);
        server.tell_cloud(cloud(Readiness::Preparing {
            done: Vec::new(),
            step: None,
        }));
        let joins = joined.then(|| Line::marked(Mark::Done, "buildbox joined your devices"));
        let preparing = Line::marked(Mark::Working, "Preparing buildbox for Cloud");
        let says: Vec<Line> = joins.into_iter().chain([preparing]).collect();
        until(cx, "being prepared", |cx| shown(&sheet, cx) == (says.clone(), false));
        assert_eq!(prepares(&server), 1, "joined {joined}: prepared again more than once");
        cx.update(modal::close);
    }
}

/// A server ready for Cloud, or being prepared, as it answers is left as it is: the sheet asks
/// it nothing, the one ready being in the pool already, as a server added again is.
#[gpui_kit::test]
fn a_server_ready_or_being_prepared_as_it_answers_isnt_prepared_again(cx: &mut TestAppContext) {
    let preparing = Readiness::Preparing {
        done: Vec::new(),
        step: None,
    };
    for (at, joined, readiness, says) in [
        (
            ("add-server-ready", 1),
            false,
            Readiness::Ready,
            vec![Line::marked(Mark::Done, "buildbox is ready for Cloud.")],
        ),
        (
            ("add-server-preparing", 3),
            true,
            preparing,
            vec![
                Line::marked(Mark::Done, "buildbox joined your devices"),
                Line::marked(Mark::Working, "Preparing buildbox for Cloud"),
            ],
        ),
    ] {
        let (_window, sheet, server, fed) = admitted(at, joined, Some(readiness.clone()), cx);
        until(cx, "the server answered", |cx| {
            cx.read(|cx| matches!(sheet.read(cx).stage, Stage::Heard { .. }))
        });
        assert_eq!(shown(&sheet, cx).0, says);
        let host = HostId::Member(fed.admitted[0].device);
        assert!(
            prepares(&server) == 0 && !cx.read(|cx| workspace_service::trying(&host, cx)),
            "{readiness:?}: nothing asked"
        );
        cx.update(modal::close);
    }
}

/// Once the server is ready, the sheet's last button is Next while this Mac keeps a Claude account
/// the server isn't paired with, and goes on to pairing it with them in a dialog of its own, over
/// the app's window; Done while it keeps none.
#[gpui_kit::test]
fn a_ready_server_goes_on_to_pairing_with_the_claude_accounts_this_mac_keeps(
    cx: &mut TestAppContext,
) {
    let sandbox = two_kept();
    sandbox.http.queue_json(USAGE, 200, &usage(41.));
    cx.update(|cx| cx.set_global(TestEnv(sandbox.env())));
    let (_window, sheet, _server, _fed) =
        admitted(("add-server-pairing", 4), true, Some(Readiness::Ready), cx);
    let accounts = cx.update(|cx| accounts::accounts(cx));
    cx.update(accounts::window_activated);
    let gateway = pool_on(&accounts, cx);
    given_back(&accounts, &gateway, cx);
    until(cx, "buildbox ready, and done", |cx| shown(&sheet, cx).1);
    assert_eq!(cx.read(|cx| sheet.read(cx).ending(true, cx)), Closing::Pairing);

    let over = cx.read(modal::window).expect("the sheet");
    let cx = &mut VisualTestContext::from_window(over, cx);
    cx.update(|window, cx| sheet.update(cx, |sheet, cx| sheet.close(Closing::Pairing, window, cx)));
    cx.run_until_parked();
    assert!(cx.read(modal::current::<AddHost>).is_none(), "the sheet closed");
    assert!(cx.read(modal::current::<Pairing>).is_some(), "pairing asks for the accounts");
}
