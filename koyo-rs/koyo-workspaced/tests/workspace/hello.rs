use std::io::BufReader;

use koyo_frame::lines;
use koyo_frame::{Behind, Side};
use koyo_workspace_control::protocol::{MAX_CLIENT_FRAME, MAX_SERVER_FRAME};
use koyo_workspace_control::{ClientFrame, DAEMON_VERSION, Hello, PROTOCOL, ServerFrame, Welcome};

use crate::Host;

/// What the service answers a hello of `protocol` from Koyo `release`, and whether it then
/// hangs up.
fn answer(host: &Host, protocol: u32, release: &str) -> (ServerFrame, bool) {
    let stream = koyo_daemon::connect(&host.own.dir().socket()).unwrap();
    let hello = ClientFrame::Hello(Hello {
        protocol,
        release: release.into(),
    });
    lines::write_frame(&mut &stream, &hello, MAX_CLIENT_FRAME).unwrap();
    let mut reader = BufReader::new(stream);
    let answer = lines::read_frame(&mut reader, MAX_SERVER_FRAME)
        .unwrap()
        .unwrap();
    let hung_up = lines::read_frame::<_, ServerFrame>(&mut reader, MAX_SERVER_FRAME)
        .unwrap()
        .is_none();
    (answer, hung_up)
}

#[test]
fn a_client_is_welcomed_and_one_of_another_protocol_told_which_side_is_behind_and_let_go() {
    let host = Host::new();
    let release = env!("CARGO_PKG_VERSION");
    assert_eq!(
        host.client.welcome().unwrap(),
        Welcome {
            protocol: PROTOCOL,
            release: release.into(),
            daemon: DAEMON_VERSION,
        }
    );
    let (newer, hung_up) = answer(&host, PROTOCOL + 1, "9.0.0");
    assert_eq!(
        newer,
        ServerFrame::Behind {
            protocol: PROTOCOL,
            release: release.into(),
            behind: Behind {
                side: Side::Host,
                needs: "9.0.0".into(),
            },
        }
    );
    assert!(hung_up);
    let (older, hung_up) = answer(&host, PROTOCOL - 1, "0.0.1");
    assert_eq!(
        older,
        ServerFrame::Behind {
            protocol: PROTOCOL,
            release: release.into(),
            behind: Behind {
                side: Side::Client,
                needs: release.into(),
            },
        }
    );
    assert!(hung_up);
}
