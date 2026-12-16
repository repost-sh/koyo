//! Several devices on one terminal: its size and theme are the client's last typed on, else
//! the one attached first's. A second device attaching doesn't
//! resize it; typing on it takes the size and the theme; its leaving, the stream it showed the
//! terminal on let go, gives them back. Looking at it or scrolling it isn't typing, and a client
//! that writes without attaching never leads. Closing it closes it for every client.

use koyo_term_control::client::Attachment;
use koyo_term_control::{
    AttachMode, ClientKind, EventKind, Handle, Hello, SendRequest, Size, TermDir, Theme,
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

fn attach(client: &Client, handle: &Handle, cols: u16, rows: u16) -> Attachment {
    let size = Some(Size::cells(cols, rows));
    (client.connection)
        .attach(handle, size, AttachMode::Control, None)
        .unwrap()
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
fn the_size_and_theme_follow_the_client_last_typed_on() {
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
    let at_mac = attach(&mac, &handle, 100, 30);
    at_mac.ready();
    assert_eq!(size(&mac, &handle), (100, 30), "the first attached leads");
    let at_phone = attach(&phone, &handle, 40, 20);
    assert_eq!(
        size(&mac, &handle),
        (40, 20),
        "opening on mobile resizes to mobile"
    );
    assert!(
        mac.record(&handle)
            .lead
            .as_ref()
            .is_some_and(koyo_term_control::Actor::is_mobile),
        "mobile is reported as leading"
    );

    at_mac.typist.lead().unwrap();
    wait_until("desktop taking lead restores its size", || {
        size(&mac, &handle) == (100, 30)
    });
    assert!(
        mac.record(&handle).lead.as_ref().is_some_and(|lead| !lead.is_mobile()),
        "desktop is reported as leading after take_lead"
    );

    relay.connection.claim(&handle, false, None).unwrap();
    ask(&relay, &handle);
    at_mac.output_until("scheme=[?997;2n size=30 100");
    assert_eq!(
        size(&mac, &handle),
        (100, 30),
        "a relay's send doesn't lead"
    );

    at_phone
        .typist
        .input(b"\x1b[I\x1b[<64;5;5M\x1b[O")
        .unwrap();
    phone.screen(&handle);
    assert_eq!(
        size(&mac, &handle),
        (100, 30),
        "focus and the wheel aren't typing"
    );

    relay.connection.release(&handle).unwrap();
    at_phone.typist.input(b"q").unwrap();
    at_mac.output_until("scheme=[?997;1n size=20 40");
    assert_eq!(
        size(&mac, &handle),
        (40, 20),
        "typing takes the size and the theme"
    );

    drop(at_phone);
    wait_until("leaving to give the size back", || {
        size(&mac, &handle) == (100, 30)
    });
    ask(&cli, &handle);
    at_mac.output_until("scheme=[?997;2n size=30 100");

    mac.connection.close_terminal(&handle).unwrap();
    for client in [&mac, &phone] {
        client.event_until(&handle, |event| matches!(event, EventKind::Closed));
    }
}
