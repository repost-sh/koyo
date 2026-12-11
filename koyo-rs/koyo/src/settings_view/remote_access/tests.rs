use gpui_kit::TestAppContext;
use koyo_gateway_control::update::{Daemon, Step, Terminal};
use koyo_gateway_control::{Behind, JoinCode, Snapshot, System};
use koyo_host::remote::{Held, Running, State};
use koyo_workspace_control::{Check, Request, Unready};

use super::super::SettingsPage;
use super::join::typed;
use super::*;
use crate::remote_access::stand_in::{self, alone, among_three, member, no_tailscale};
use crate::hosts;
use crate::remote_access::{Updating, took as feed};
use crate::test_support::{click, draw, drawn, shell_on};
use crate::workspace_service::stand_in::{StandIn, cloud, keeping, until};
use crate::workspace_service::{cloud_ended, told_cloud, try_again, trying};

/// What the page says: each section's title, and each of its rows' title and what it says.
fn said(cx: &mut TestAppContext) -> Vec<String> {
    cx.read(|cx| sections(cx).iter().flat_map(SettingsSection::words).collect())
}

fn fed(snapshot: &Snapshot, cx: &mut TestAppContext) -> Vec<String> {
    cx.update(|cx| feed(Some(snapshot), cx));
    said(cx)
}

#[gpui_kit::test]
fn the_page_says_how_remote_access_stands_and_lists_your_devices_as_the_feed_says_them(
    cx: &mut TestAppContext,
) {
    cx.update(crate::test_support::init);
    let (switch, awake) = ("Remote access:", "Stay awake while plugged in");
    assert_eq!(said(cx), [switch, "Remote access: Checking whether it's on"]);
    assert_eq!(mark_of("Remote access", cx), Some(Mark::Working));

    let access = cx.update(|cx| remote_access(cx));
    cx.update(|cx| stand_in::off(&access, cx));
    let off = "Remote access: Reach your other computers' chats and terminals, and this one's from \
               them, over Tailscale.";
    assert_eq!(said(cx), [switch, off]);
    assert_eq!(mark_of("Remote access", cx), None);

    let (devices, hosts) = ("Your devices:", "Servers over SSH: Checking what this Koyo can add");
    let on = "Remote access: On at 100.101.102.103.";
    cx.update(|cx| stand_in::on(&access, alone().status, cx));
    assert_eq!(said(cx), [switch, on, awake, devices, "Your devices: Looking for them"]);
    assert_eq!(mark_of("Your devices", cx), Some(Mark::Working));
    let this_mac = "koyo-macbook: Only this Mac so far.";
    let no_tailscale_here = "Remote access: Tailscale isn't running on this Mac.";
    assert_eq!(
        fed(&no_tailscale(), cx),
        [switch, no_tailscale_here, awake, devices, this_mac, hosts]
    );
    assert_eq!(mark_of("Servers over SSH", cx), Some(Mark::Working));
    assert_eq!(
        fed(&alone(), cx),
        [switch, on, awake, devices, this_mac, hosts]
    );
    assert_eq!(
        fed(&among_three().unwrap(), cx),
        [
            switch,
            on,
            awake,
            devices,
            "koyo-macbook: This Mac",
            "Felipe's iPhone: Connected",
            "buildbox: Offline",
            "koyo-studio: Needs Koyo 1.9 or later",
            hosts,
        ]
    );
    assert!(cx.read(|cx| SettingsPage::RemoteAccess.matches("needs koyo 1.9", cx)));
}

#[gpui_kit::test]
fn while_remote_access_switches_the_row_says_so_and_the_switch_shows_where_it_goes_until_there(
    cx: &mut TestAppContext,
) {
    cx.update(crate::test_support::init);
    let access = cx.update(|cx| remote_access(cx));
    let stands = |cx: &mut TestAppContext| {
        let position = cx.read(|cx| position(remote_access(cx).read(cx)));
        (said(cx), mark_of("Remote access", cx), position)
    };
    let words = |said: &[&str]| said.iter().map(|word| (*word).to_owned()).collect::<Vec<_>>();
    let switch = "Remote access:";
    cx.update(|cx| stand_in::off(&access, cx));

    cx.update(|cx| stand_in::switching(&access, true, cx));
    let mut no_network = alone();
    no_network.status.listening = Listening::Off;
    fed(&no_network, cx);
    let turning_on = words(&[switch, "Remote access: Turning on"]);
    assert_eq!(stands(cx), (turning_on, Some(Mark::Working), (true, false)));

    cx.update(|cx| stand_in::switched(&access, State::On(alone().status), cx));
    let on = "Remote access: On at 100.101.102.103.";
    let devices = ["Your devices:", "Your devices: Looking for them"];
    let on = words(&[switch, on, "Stay awake while plugged in", devices[0], devices[1]]);
    assert_eq!(stands(cx), (on, None, (true, true)));

    cx.update(|cx| stand_in::switching(&access, false, cx));
    let turning_off = words(&[switch, "Remote access: Turning off"]);
    assert_eq!(stands(cx), (turning_off, Some(Mark::Working), (false, false)));

    cx.update(|cx| stand_in::switched(&access, State::Off, cx));
    let off = "Remote access: Reach your other computers' chats and terminals, and this one's from \
               them, over Tailscale.";
    assert_eq!(stands(cx), (words(&[switch, off]), None, (false, true)));
}

#[test]
fn switching_while_terminals_run_asks_naming_them() {
    let running = ["build", "serve"].map(|name| Running {
        name: name.to_owned(),
        cwd: "/Users/person/koyo".into(),
    });
    let on = switching(true, &running);
    assert_eq!(
        (on.title.as_str(), on.text.as_str(), on.yes),
        (
            "Turn on remote access?",
            "Switching remote access on ends the terminals running on this Mac: build, serve.",
            "Turn On"
        )
    );
    let off = switching(false, &running[..1]);
    assert_eq!(
        (off.title.as_str(), off.text.as_str(), off.yes),
        (
            "Turn off remote access?",
            "Switching remote access off ends the terminals running on this Mac: build.",
            "Turn Off"
        )
    );
    assert!(on.tone == Tone::Danger && off.tone == Tone::Danger);
}

#[test]
fn a_join_takes_the_address_and_code_as_typed_and_refuses_what_isnt_one() {
    let code: JoinCode = "KOYO:100.101.102.103:6278/48219937".parse().unwrap();
    for (address, typed_code) in [
        ("100.101.102.103", "4821 9937"),
        (" 100.101.102.103 ", "48219937"),
        ("100.101.102.103:6278", "4821 9937"),
        ("", "100.101.102.103 · 4821 9937"),
    ] {
        assert_eq!(
            typed(address, typed_code),
            Some(code),
            "{address:?} {typed_code:?}"
        );
    }
    for (address, typed_code) in [
        ("100.101.102.103", "4821 993"),
        ("koyo-studio", "4821 9937"),
        ("100.101.102.103", ""),
    ] {
        assert_eq!(
            typed(address, typed_code),
            None,
            "{address:?} {typed_code:?}"
        );
    }
}

/// What the row of the device `title` says.
fn row_of(title: &str, cx: &mut TestAppContext) -> Option<String> {
    let row = format!("{title}: ");
    (said(cx).into_iter()).find_map(|word| word.strip_prefix(&row).map(str::to_owned))
}

/// The mark beside what the row of the device `title` says.
fn mark_of(title: &str, cx: &mut TestAppContext) -> Option<Mark> {
    cx.read(|cx| sections(cx).iter().find_map(|section| section.titled(title)?.stands_marked()))
}

#[gpui_kit::test]
fn a_device_updating_says_where_it_stands_in_its_row(cx: &mut TestAppContext) {
    cx.update(crate::test_support::init);
    let three = among_three().unwrap();
    fed(&three, cx);
    let studio = three.members[0].device;
    let access = cx.update(|cx| remote_access(cx));
    let release = env!("CARGO_PKG_VERSION");
    for (updating, says, mark) in [
        (Updating::Asked, format!("Updating to Koyo {release}"), Mark::Working),
        (
            Updating::Step(Step::Downloading { received: 2, of: 5 }),
            format!("Downloading Koyo {release}: 40%"),
            Mark::Working,
        ),
        (
            Updating::Step(Step::Restarting(Daemon::Terminals)),
            format!("Restarting the terminal daemon on Koyo {release}"),
            Mark::Working,
        ),
        (
            Updating::Reconnecting,
            format!("Updated to Koyo {release}. Reconnecting"),
            Mark::Working,
        ),
        (
            Updating::Failed("Koyo is open on that Mac. Update it there.".to_owned()),
            "Couldn't update. Koyo is open on that Mac. Update it there.".to_owned(),
            Mark::Failed,
        ),
    ] {
        cx.update(|cx| stand_in::updating(&access, studio, updating, cx));
        assert_eq!(row_of("koyo-studio", cx), Some(says));
        assert_eq!(mark_of("koyo-studio", cx), Some(mark));
    }
}

/// A server's row says how Cloud stands there after how it stands, once the server said: ready,
/// beside a check while it's connected and current, being prepared, beside a spinner, or why it
/// isn't ready, beside an X; and before, or on a Mac, with no mark. An X goes before a spinner:
/// an update that failed while Cloud is being prepared, or Cloud there not ready while the
/// server updates, has it.
#[gpui_kit::test]
fn a_servers_row_says_and_marks_how_cloud_stands_there(cx: &mut TestAppContext) {
    cx.update(crate::test_support::init);
    let buildbox = member(1, "buildbox", true, None);
    let host = HostId::Member(buildbox.device);
    let listening = alone().status.listening;
    let fed_with = |buildbox: Member, cx: &mut TestAppContext| {
        let members = vec![stand_in::this_mac(), buildbox];
        fed(&stand_in::snapshot(listening.clone(), members), cx);
    };
    fed_with(buildbox.clone(), cx);
    assert_eq!(row_of("buildbox", cx).as_deref(), Some("Connected"), "nothing until it's heard");
    assert_eq!(mark_of("buildbox", cx), None);
    let on_linux = Member {
        system: Some(System::Linux),
        ..buildbox.clone()
    };
    fed_with(on_linux, cx);
    assert_eq!(
        row_of("buildbox", cx).as_deref(),
        Some("Connected"),
        "a Linux server says nothing of Claude accounts"
    );
    fed_with(buildbox.clone(), cx);
    let cut_off = Readiness::NotReady {
        reason: Unready::NoNetwork {
            bridge: "koyobr0".to_owned(),
            failed: Check::Name,
        },
        done: Vec::new(),
        failed: Some(koyo_workspace_control::Step::Network),
    };
    let preparing = Readiness::Preparing {
        done: vec![koyo_workspace_control::Step::Network],
        step: Some(koyo_workspace_control::Step::Base),
    };
    for (readiness, says, mark) in [
        (Readiness::Ready, "Connected · Ready for Cloud", Mark::Done),
        (preparing.clone(), "Connected · Preparing for Cloud", Mark::Working),
        (
            cut_off.clone(),
            "Connected · Koyo's containers on buildbox get no network: something drops their \
             requests to buildbox on koyobr0, as a firewall does. Let them through, then choose \
             Try Again.",
            Mark::Failed,
        ),
    ] {
        cx.update(|cx| told_cloud(host, cloud(readiness), cx));
        assert_eq!(row_of("buildbox", cx).as_deref(), Some(says));
        assert_eq!(mark_of("buildbox", cx), Some(mark));
        cx.update(|cx| cloud_ended(&host, cx));
        assert_eq!(row_of("buildbox", cx).as_deref(), Some(says), "as it last was");
        assert_eq!(mark_of("buildbox", cx), None, "none till its service says it again");
    }

    let on_a_mac = Readiness::NotReady {
        reason: Unready::NotLinux,
        done: Vec::new(),
        failed: None,
    };
    let behind = Behind::ThatDevice {
        needs: "99.0".parse().unwrap(),
    };
    for (member, readiness) in [
        (member(1, "buildbox", false, None), Readiness::Ready),
        (member(1, "buildbox", true, Some(behind)), Readiness::Ready),
        (buildbox.clone(), on_a_mac),
    ] {
        fed_with(member, cx);
        cx.update(|cx| told_cloud(host, cloud(readiness), cx));
        assert_eq!(mark_of("buildbox", cx), None);
    }

    fed_with(buildbox.clone(), cx);
    let access = cx.update(|cx| remote_access(cx));
    let failed = Updating::Failed("buildbox didn't answer.".to_owned());
    for (updating, readiness) in [(failed, preparing), (Updating::Asked, cut_off)] {
        cx.update(|cx| stand_in::updating(&access, buildbox.device, updating, cx));
        cx.update(|cx| told_cloud(host, cloud(readiness), cx));
        assert_eq!(mark_of("buildbox", cx), Some(Mark::Failed));
    }
}

/// A server that isn't ready for Cloud has Try Again on its row, which asks it to prepare again,
/// as the sheet's does, and spins until it answers; once it's ready, the row has none.
#[gpui_kit::test]
fn try_again_on_a_servers_row_asks_it_to_prepare_for_cloud_again(cx: &mut TestAppContext) {
    let (window, shell, _) = shell_on("remote-access-try-again", cx);
    let buildbox = member(1, "buildbox", true, None);
    let device = buildbox.device;
    let (server, workspace) = StandIn::serve(keeping(&[]));
    let reached = hosts::Member {
        workspace,
        ..hosts::Member::unreachable(device, "buildbox")
    };
    cx.update(|cx| hosts::set_members(cx, vec![reached]));
    let listening = alone().status.listening;
    fed(&stand_in::snapshot(listening, vec![stand_in::this_mac(), buildbox]), cx);
    shell.update(cx, |shell, cx| shell.open_settings_page(Some(SettingsPage::RemoteAccess), cx));
    let no_incus = "Connected · Incus doesn't answer on buildbox. Run Add Server over SSH again to \
                    set it up.";
    until(cx, "the row says why the server isn't ready", |cx| {
        row_of("buildbox", cx).as_deref() == Some(no_incus)
    });

    let button = format!("remote-access-try-again-{device}");
    draw(window, cx);
    click(window, &button, cx);
    until(cx, "the server asked to prepare again", |_| {
        server.asked().contains(&Request::PrepareCloud)
    });
    let host = HostId::Member(device);
    let asked = cx.update(|cx| try_again(host, cx));
    assert!(cx.read(|cx| trying(&host, cx)), "it spins while the server is asked");
    until(cx, "the server's answer", |cx| !cx.read(|cx| trying(&host, cx)));
    drop(asked);

    server.tell_cloud(cloud(Readiness::Ready));
    until(cx, "the server ready", |cx| {
        row_of("buildbox", cx).as_deref() == Some("Connected · Ready for Cloud")
    });
    assert!(drawn(window, &button, cx).is_none(), "no Try Again once it's ready");
}

#[gpui_kit::test]
fn a_device_ahead_of_this_mac_says_this_mac_needs_its_release(cx: &mut TestAppContext) {
    cx.update(crate::test_support::init);
    let ahead = member(
        4,
        "koyo-air",
        true,
        Some(Behind::ThisDevice {
            needs: "1.9".parse().unwrap(),
        }),
    );
    fed(
        &stand_in::snapshot(alone().status.listening, vec![stand_in::this_mac(), ahead]),
        cx,
    );
    assert_eq!(
        row_of("koyo-air", cx),
        Some("This Mac needs Koyo 1.9 or later".to_owned())
    );
}

#[test]
fn an_update_that_would_end_terminals_or_chats_asks_naming_them() {
    let build = Terminal {
        name: "build".to_owned(),
        folder: "/home/ana/app".to_owned(),
    };
    let both = Held {
        terminals: vec![
            build.clone(),
            Terminal {
                name: "serve".to_owned(),
                ..build
            },
        ],
        chats: vec!["Fix the login".to_owned()],
    };
    assert_eq!(
        update::ending("koyo-studio", &both),
        "Updating koyo-studio ends the terminals running there: build, serve; and the chats at \
         work there: Fix the login."
    );
    let chats = Held {
        terminals: Vec::new(),
        ..both
    };
    assert_eq!(
        update::ending("koyo-studio", &chats),
        "Updating koyo-studio ends the chats at work there: Fix the login."
    );
}
