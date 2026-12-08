//! Add Host over SSH's terminal in its daemon: one the sheet lets go of before its daemon
//! answered the open is closed there as the answer comes, so none is left running unseen.

use gpui_kit::{AppContext as _, TestAppContext};
use koyo_gateway_control::DeviceId;
use koyo_term_control::Program;
use koyo_term_session::test_host::Host;

use super::{AddHost, open};
use crate::hosts::{self, Hosts, Member};
use crate::modal;
use crate::place::HostId;
use crate::remote_access::enrolment;
use crate::test_support::shell_on;
use crate::workspace_service::stand_in::until;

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
