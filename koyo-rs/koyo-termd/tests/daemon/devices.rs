//! Several devices on one terminal (`docs/remote.md` 6.3, D13): its size and theme are the
//! client's last typed on, else the one attached first's. A second device attaching doesn't
//! resize it; typing on it takes the size and the theme; its leaving gives them back. Looking
//! at it or scrolling it isn't typing, and a client that writes without attaching never leads.
//! Closing it closes it for every client.

use koyo_term_control::{
    AttachMode, ClientKind, Connection, EventKind, Handle, Hello, RequestBody, ResponseBody,
    SendRequest, Size, TermDir, Theme,
};

use super::{Client, StopOnDrop, connect, own, test_dir};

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
    let (tx, inbox) = koyo_term_control::client::inbox();
    let stream = own(dir).connect().unwrap();
    let hello = Hello::new(kind, "test", "0");
    let (connection, welcome) = Connection::over(stream, &hello, tx).unwrap();
    Client {
        connection,
        inbox,
        welcome,
    }
}

fn said(client: &Client, theme: Theme) {
    client
        .connection
        .request(RequestBody::Theme(theme))
        .unwrap();
}

fn attach(client: &Client, handle: &Handle, cols: u16, rows: u16) -> u32 {
    let request = RequestBody::Attach {
        handle: handle.clone(),
        size: Some(Size::cells(cols, rows)),
        mode: AttachMode::Control,
        since_offset: None,
    };
    match client.connection.request(request).unwrap() {
        ResponseBody::Attached { index, .. } => index,
        other => panic!("{other:?}"),
    }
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
    writer.connection.request(RequestBody::Send(send)).unwrap();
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
    mac.ready(at_mac);
    assert_eq!(size(&mac, &handle), (100, 30), "the first attached leads");
    let at_phone = attach(&phone, &handle, 40, 20);
    assert_eq!(
        size(&mac, &handle),
        (100, 30),
        "a second attach doesn't resize"
    );

    let claim = RequestBody::Claim {
        handle: handle.clone(),
        takeover: false,
        reason: None,
    };
    relay.connection.request(claim).unwrap();
    ask(&relay, &handle);
    mac.output_until(at_mac, "scheme=[?997;2n size=30 100");
    assert_eq!(
        size(&mac, &handle),
        (100, 30),
        "a relay's send doesn't lead"
    );

    phone
        .connection
        .input(at_phone, b"\x1b[I\x1b[<64;5;5M\x1b[O")
        .unwrap();
    phone.screen(&handle);
    assert_eq!(
        size(&mac, &handle),
        (100, 30),
        "focus and the wheel aren't typing"
    );

    let release = RequestBody::Release {
        handle: handle.clone(),
    };
    relay.connection.request(release).unwrap();
    phone.connection.input(at_phone, b"q").unwrap();
    mac.output_until(at_mac, "scheme=[?997;1n size=20 40");
    assert_eq!(
        size(&mac, &handle),
        (40, 20),
        "typing takes the size and the theme"
    );

    let detach = RequestBody::Detach {
        handle: handle.clone(),
    };
    phone.connection.request(detach).unwrap();
    assert_eq!(
        size(&mac, &handle),
        (100, 30),
        "leaving gives the size back"
    );
    ask(&cli, &handle);
    mac.output_until(at_mac, "scheme=[?997;2n size=30 100");

    let close = RequestBody::Close {
        handle: handle.clone(),
        force: true,
    };
    mac.connection.request(close).unwrap();
    for client in [&mac, &phone] {
        client.event_until(&handle, |event| matches!(event, EventKind::Closed));
    }
}
