//! Several devices on one terminal: its size and theme belong to the control view last focused
//! or typed into, and stay at that view's last size and theme after it leaves until another view
//! focuses or types into the terminal. An unfocused attach never steals lead, a reconnecting
//! leader resumes unless another view took lead meanwhile, passive focus/wheel reports and a
//! relay's `Send` never lead, and closing it closes it for every client.

use koyo_term_control::client::Attachment;
use koyo_term_control::{
    AttachOptions, ClientKind, EventKind, Handle, Hello, SendRequest, Size, TermDir, Theme,
};

use super::{Client, Shows as _, StopOnDrop, connect, own, test_dir, wait_until};

const LIGHT: Theme = Theme {
    foreground: [20, 20, 22],
    background: [250, 250, 250],
    dark: false,
};
const DARK: Theme = Theme {
    foreground: [230, 230, 230],
    background: [10, 10, 12],
    dark: true,
};

/// A program that, at each `q` it reads, asks the terminal whether its theme is light or dark
/// and prints the answer with the size, and reads past every other key, until its input ends.
/// POSIX sh: `dd` reads one byte at a time, the `.` after it keeping a newline read.
const ASKS: &str = r#"stty -echo -icanon min 1 time 0; echo ready; while key=$(dd bs=1 count=1 2>/dev/null; echo .); [ "$key" != . ]; do if [ "$key" = q. ]; then printf '\033[?996n'; reply=$(dd bs=1 count=9 2>/dev/null); printf 'scheme=%s size=%s\n' "${reply#?}" "$(stty size)"; fi; done"#;

/// A device whose view leaves the terminal's queries to the daemon, which answers them in the
/// theme of whoever leads.
fn device(dir: &TermDir, kind: ClientKind) -> Client {
    let hello = Hello {
        snapshot_format: Some(koyo_term_engine::snapshot_format()),
        ..Hello::new(kind, "test", "0")
    };
    let (connection, events) = own(dir).connection(&hello).unwrap();
    let welcome = connection.welcome().clone();
    Client {
        connection,
        events,
        welcome,
    }
}

fn said(client: &Client, theme: Theme) {
    client.connection.set_theme(theme).unwrap();
}

fn attach(client: &Client, handle: &Handle, cols: u16, rows: u16, lead: bool) -> Attachment {
    let options = AttachOptions::control(Some(Size::cells(cols, rows)), None).with_lead(lead);
    client.connection.attach(handle, options).unwrap()
}

fn size(client: &Client, handle: &Handle) -> (u16, u16) {
    let size = client.record(handle).size;
    (size.cols, size.rows)
}

/// Writes `q` without attaching, as a request: the terminal answers in the theme and size of
/// whoever leads it.
fn ask(writer: &Client, handle: &Handle) {
    let send = SendRequest {
        handle: handle.clone(),
        text: Some("q".into()),
        paste: None,
        keys: Vec::new(),
        enter: false,
        interrupt: false,
    };
    writer.connection.send(&send).unwrap();
}

#[test]
fn the_size_and_theme_follow_the_view_last_focused_and_stay_after_it_leaves() {
    let dir = test_dir("devices");
    let _stop = StopOnDrop(dir.clone());
    let mac = device(&dir, ClientKind::App);
    let phone = device(&dir, ClientKind::Mobile);
    let cli = connect(&dir, ClientKind::Cli);
    let relay = connect(&dir, ClientKind::Relay);
    said(&mac, LIGHT);
    said(&phone, DARK);
    let cwd = dir.root().parent().unwrap().to_path_buf();
    let (terminal, _) = mac.open("devices", &cwd, &["/bin/sh", "-c", ASKS], false);
    let handle = terminal.handle;
    let at_mac = attach(&mac, &handle, 100, 30, false);
    at_mac.ready();
    assert_eq!(size(&mac, &handle), (100, 30), "the first attached leads");

    let at_phone = attach(&phone, &handle, 40, 20, false);
    assert_eq!(
        size(&mac, &handle),
        (100, 30),
        "an unfocused attach doesn't steal lead"
    );

    at_phone.typist.lead().unwrap();
    wait_until("mobile focusing takes size", || size(&mac, &handle) == (40, 20));
    assert!(
        mac.record(&handle)
            .lead
            .as_ref()
            .is_some_and(koyo_term_control::Actor::is_mobile),
        "mobile is reported as leading"
    );

    drop(at_phone);
    wait_until("departed leader clears active lead", || {
        mac.record(&handle).lead.is_none()
    });
    assert_eq!(
        size(&mac, &handle),
        (40, 20),
        "leaving keeps the departed leader's size instead of snapping back"
    );
    at_mac.typist.resize(Size::cells(120, 35)).unwrap();
    ask(&cli, &handle);
    at_mac.output_until("scheme=[?997;1n size=20 40");
    assert_eq!(
        size(&mac, &handle),
        (40, 20),
        "resizing an unfocused view doesn't steal a kept size"
    );

    at_mac.typist.lead().unwrap();
    wait_until("desktop focusing restores its latest size", || {
        size(&mac, &handle) == (120, 35)
    });
    relay.connection.claim(&handle, false, None).unwrap();
    ask(&relay, &handle);
    at_mac.output_until("scheme=[?997;2n size=35 120");
    assert_eq!(size(&mac, &handle), (120, 35), "a relay's send doesn't lead");
    relay.connection.release(&handle).unwrap();

    let at_phone = attach(&phone, &handle, 40, 20, true);
    assert_eq!(
        size(&mac, &handle),
        (40, 20),
        "attaching focused takes size immediately"
    );
    at_mac
        .typist
        .input(b"\x1b[I\x1b[<64;5;5M\x1b[O")
        .unwrap();
    mac.screen(&handle);
    assert_eq!(
        size(&mac, &handle),
        (40, 20),
        "passive focus and wheel reports aren't typing"
    );

    at_mac.typist.input(b"q").unwrap();
    at_phone.output_until("scheme=[?997;2n size=35 120");
    assert_eq!(
        size(&mac, &handle),
        (120, 35),
        "typing takes size and theme"
    );

    mac.connection.close_terminal(&handle).unwrap();
    for client in [&mac, &phone] {
        client.event_until(&handle, |event| matches!(event, EventKind::Closed));
    }
}

#[test]
fn a_reconnecting_leader_resumes_unless_another_view_focused_meanwhile() {
    let dir = test_dir("devices-reconnect");
    let _stop = StopOnDrop(dir.clone());
    let mac = device(&dir, ClientKind::App);
    let phone = device(&dir, ClientKind::Mobile);
    let cwd = dir.root().parent().unwrap().to_path_buf();
    let (terminal, _) = mac.open("reconnect", &cwd, &["/bin/sh", "-c", ASKS], false);
    let handle = terminal.handle;
    let at_mac = attach(&mac, &handle, 100, 30, false);
    at_mac.ready();
    let at_phone = attach(&phone, &handle, 40, 20, true);
    assert_eq!(size(&mac, &handle), (40, 20));

    drop(at_phone);
    wait_until("mobile detached", || mac.record(&handle).lead.is_none());
    let at_phone = attach(&phone, &handle, 50, 22, false);
    assert_eq!(
        size(&mac, &handle),
        (50, 22),
        "same device reconnecting resumes its kept lead"
    );
    at_phone.typist.resize(Size::cells(55, 24)).unwrap();
    wait_until("resumed leader can still resize", || {
        size(&mac, &handle) == (55, 24)
    });

    mac.connection.pin(&handle, Some((70, 15))).unwrap();
    assert_eq!(size(&mac, &handle), (70, 15));
    drop(at_phone);
    wait_until("mobile detached while pinned", || {
        mac.record(&handle).lead.is_none()
    });
    mac.connection.pin(&handle, None).unwrap();
    assert_eq!(
        size(&mac, &handle),
        (55, 24),
        "unpinning restores the departed leader's kept size"
    );

    at_mac.typist.lead().unwrap();
    wait_until("desktop focusing takes lead", || {
        size(&mac, &handle) == (100, 30)
    });
    let _reconnected = attach(&phone, &handle, 40, 20, false);
    assert_eq!(
        size(&mac, &handle),
        (100, 30),
        "reconnecting unfocused doesn't steal lead from another device"
    );
}
