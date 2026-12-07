use gpui_kit::TestAppContext;
use koyo_gateway_control::update::{Daemon, Step, Terminal};
use koyo_gateway_control::{Behind, JoinCode, Snapshot};
use koyo_host::remote::{Held, Running};

use super::super::SettingsPage;
use super::join::typed;
use super::*;
use crate::remote_access::stand_in::{self, alone, among_three, member, no_tailscale};
use crate::remote_access::{Updating, took as feed};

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
    assert_eq!(said(cx), [switch, "Remote access: Checking…"]);

    let access = cx.update(|cx| remote_access(cx));
    cx.update(|cx| stand_in::off(&access, cx));
    let off = "Remote access: Reach your other computers' chats and terminals, and this one's from \
               them, over Tailscale.";
    assert_eq!(said(cx), [switch, off]);

    let (devices, hosts) = ("Your devices:", "Hosts over SSH: Checking…");
    let this_mac = "koyo-macbook: Only this Mac so far.";
    let no_tailscale_here = "Remote access: Tailscale isn't running on this Mac.";
    assert_eq!(
        fed(&no_tailscale(), cx),
        [switch, no_tailscale_here, awake, devices, this_mac, hosts]
    );
    let on = "Remote access: On at 100.101.102.103.";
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

#[gpui_kit::test]
fn a_device_updating_says_where_it_stands_in_its_row(cx: &mut TestAppContext) {
    cx.update(crate::test_support::init);
    let three = among_three().unwrap();
    fed(&three, cx);
    let studio = three.members[0].device;
    let access = cx.update(|cx| remote_access(cx));
    let release = env!("CARGO_PKG_VERSION");
    for (updating, says) in [
        (Updating::Asked, format!("Updating to Koyo {release}…")),
        (
            Updating::Step(Step::Downloading { received: 2, of: 5 }),
            format!("Downloading Koyo {release}: 40%"),
        ),
        (
            Updating::Step(Step::Restarting(Daemon::Terminals)),
            format!("Restarting the terminal daemon on Koyo {release}…"),
        ),
        (
            Updating::Reconnecting,
            format!("Updated to Koyo {release}. Reconnecting…"),
        ),
        (
            Updating::Failed("Koyo is open on that Mac. Update it there.".to_owned()),
            "Couldn't update. Koyo is open on that Mac. Update it there.".to_owned(),
        ),
    ] {
        cx.update(|cx| stand_in::updating(&access, studio, updating, cx));
        assert_eq!(row_of("koyo-studio", cx), Some(says));
    }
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
