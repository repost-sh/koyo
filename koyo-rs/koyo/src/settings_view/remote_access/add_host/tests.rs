//! Add Server over SSH's terminal in its daemon: one the sheet lets go of before its daemon
//! answered the open is closed there as the answer comes, so none is left running unseen. And
//! Cloud on the server that joined, as the app follows it from the server's workspace service:
//! said as it changes, its firewall's lines copied, and Try Again asked of the server.

use gpui_kit::{AppContext as _, Entity, TestAppContext};
use koyo_gateway_control::DeviceId;
use koyo_term_control::Program;
use koyo_term_session::test_host::Host;
use koyo_workspace_control::{Check, Readiness, Request, Step, Unready};

use super::{AddHost, open};
use crate::hosts::{self, Hosts, Member};
use crate::modal;
use crate::place::HostId;
use crate::remote_access::enrolment::{self, Stage};
use crate::test_support::shell_on;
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

/// What the sheet says, and whether it's done, as its stage and Cloud on the server that joined
/// say.
fn shown(sheet: &Entity<AddHost>, cx: &TestAppContext) -> (Vec<String>, bool) {
    cx.read(|cx| {
        let sheet = sheet.read(cx);
        let cloud = sheet.cloud(cx);
        (sheet.stage.said(cloud), sheet.stage.done(cloud))
    })
}

/// The sheet says Cloud on the server that joined as the server's workspace service says it:
/// why it isn't ready, as it first answers; the lines that let its containers through a firewall,
/// which Copy copies, and Try Again, which asks the server to prepare it again; then where the
/// preparation is, and ready for Cloud, which is done.
#[gpui_kit::test]
fn the_sheet_follows_cloud_on_the_server_that_joined_and_try_again_prepares_it_again(
    cx: &mut TestAppContext,
) {
    let (window, _shell, _) = shell_on("add-server-cloud", cx);
    let device = DeviceId::from_bytes([6; 32]);
    let (server, workspace) = StandIn::serve(keeping(&[]));
    let buildbox = Member {
        workspace,
        ..Member::unreachable(device, "buildbox")
    };
    cx.update(|cx| hosts::set_members(cx, vec![buildbox]));
    cx.update_window(window, |_, window, cx| open(window, cx)).unwrap();
    let sheet = cx.read(modal::current::<AddHost>).unwrap();
    sheet.update(cx, |sheet, cx| {
        let mut stage = Stage::started("felipe@buildbox", true);
        stage.joined(device, "buildbox", true);
        stage.heard(false, Vec::new());
        sheet.stage = stage;
        cx.notify();
    });
    let no_incus = "Koyo needs Incus on buildbox, and Incus isn't installed or isn't running \
                    there. Install or start it, then choose Try Again.";
    until(cx, "why it isn't ready, as the server answered", |cx| {
        shown(&sheet, cx) == (vec![no_incus.to_owned()], false)
    });

    server.tell_cloud(cloud(Readiness::NotReady {
        reason: Unready::NoNetwork {
            bridge: "koyobr0".to_owned(),
            failed: Check::Name,
        },
    }));
    let cut_off = "Koyo's containers on buildbox get no network: something drops their requests \
                   to buildbox on koyobr0, as a firewall does. Let them through, then choose Try \
                   Again.";
    until(cx, "its containers cut off", |cx| {
        shown(&sheet, cx) == (vec![cut_off.to_owned()], false)
    });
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
    until(cx, "the server asked to prepare again", |_| {
        server.asked().contains(&Request::PrepareCloud)
    });

    server.tell_cloud(cloud(Readiness::Preparing {
        step: Some(Step::Network),
    }));
    let preparing = ["Preparing buildbox for Cloud…", "Checking that containers get a network…"];
    until(cx, "where the preparation is", |cx| {
        shown(&sheet, cx) == (preparing.map(str::to_owned).to_vec(), false)
    });
    server.tell_cloud(cloud(Readiness::Ready));
    until(cx, "ready for Cloud, and done", |cx| {
        shown(&sheet, cx) == (vec!["buildbox is ready for Cloud.".to_owned()], true)
    });
}
