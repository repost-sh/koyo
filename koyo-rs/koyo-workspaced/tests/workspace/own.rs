//! The app's own service made this build's (`OwnWorkspace::make_current`). No program speaks
//! the protocol before, so a stand-in does, in the service's folder, where the app's own
//! service of the build before an update is met: it answers a hello as the service does, holds
//! the folder's lock as a daemon does, and listens until the process whose pid the lock holds
//! ends, a `sleep` of the test's.

use std::fs::File;
use std::io::{BufReader, Write as _};
use std::process::Command;
use std::sync::mpsc::{Receiver, channel};

use koyo_frame::lines;
use koyo_frame::{Behind, Side};
use koyo_workspace_control::protocol::{MAX_CLIENT_FRAME, MAX_SERVER_FRAME};
use koyo_workspace_control::{
    ClientFrame, DAEMON_VERSION, Hello, PROTOCOL, ServerFrame, Welcome, WorkspaceDir,
};

use crate::{Host, WAIT};

/// Has a service of the protocol before listen in `dir`: it tells each hello that the host is
/// behind, as the service does, and hangs up, until its process is told to stop. With the
/// hellos it was said.
fn service_of_the_protocol_before(dir: &WorkspaceDir) -> Receiver<Hello> {
    let dir = dir.daemon();
    std::fs::create_dir_all(dir.root()).unwrap();
    let mut process = Command::new("sleep").arg("600").spawn().unwrap();
    let mut lock = File::create(dir.lock()).unwrap();
    lock.lock().unwrap();
    write!(lock, "{}", process.id()).unwrap();
    let listener = koyo_daemon::bind(&dir.socket()).unwrap();
    let (stopper, stopping) = koyo_daemon::stopper().unwrap();
    std::thread::spawn(move || {
        let _ = process.wait();
        stopper.stop();
    });
    let (said, hellos) = channel();
    std::thread::spawn(move || {
        koyo_daemon::serve(&listener, &stopping, |stream| {
            let mut reader = BufReader::new(&stream);
            let Ok(Some(ClientFrame::Hello(hello))) =
                lines::read_frame(&mut reader, MAX_CLIENT_FRAME)
            else {
                return;
            };
            let behind = ServerFrame::Behind {
                protocol: PROTOCOL - 1,
                release: "0.0.1".into(),
                behind: Behind {
                    side: Side::Host,
                    needs: hello.release.clone(),
                },
            };
            let _ = lines::write_frame(&mut &stream, &behind, MAX_SERVER_FRAME);
            let _ = said.send(hello);
        });
        drop(lock);
    });
    hellos
}

/// After an update that raised the protocol, the app meets its own service of the build before,
/// which outlived it and refuses its hello: that one is stopped, and the client's next call
/// starts this build's, which answers it.
#[test]
fn the_own_service_of_another_protocol_is_stopped_and_this_builds_answers_the_next_call() {
    let host = Host::new();
    let hellos = service_of_the_protocol_before(host.own.dir());
    host.own.make_current(&host.client).unwrap();
    assert_eq!(hellos.recv_timeout(WAIT).unwrap(), Hello::new("1.0.0"));
    assert_eq!(
        host.client.welcome().unwrap(),
        Welcome {
            protocol: PROTOCOL,
            release: env!("CARGO_PKG_VERSION").into(),
            daemon: DAEMON_VERSION,
        }
    );
}
