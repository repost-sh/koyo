//! The app's own service made this build's (`OwnWorkspace::make_current`). A stand-in of another
//! build is met in the service's folder, as the app's own service of the build before an update
//! is: it writes its build beside its socket, holds the folder's lock as a daemon does, and
//! listens until the process whose pid the lock holds ends, a `sleep` of the test's, noting
//! anything a client says to it.

use std::fs::File;
use std::io::{Read as _, Write as _};
use std::process::Command;
use std::sync::mpsc::{Receiver, channel};

use koyo_workspace_control::{ClientError, DAEMON_VERSION, WorkspaceDir};

use crate::{Host, WAIT};

/// Has a service of another build listen in `dir`, until its process is told to stop: what's
/// said to it.
fn service_of_another_build(dir: &WorkspaceDir) -> Receiver<Vec<u8>> {
    let dir = dir.daemon();
    std::fs::create_dir_all(dir.root()).unwrap();
    let mut process = Command::new("sleep").arg("600").spawn().unwrap();
    let mut lock = File::create(dir.lock()).unwrap();
    lock.lock().unwrap();
    write!(lock, "{}", process.id()).unwrap();
    std::fs::write(dir.version(), "daemon 52\nrelease 0.0.1\n").unwrap();
    let listener = koyo_daemon::bind(&dir.socket()).unwrap();
    let (stopper, stopping) = koyo_daemon::stopper().unwrap();
    std::thread::spawn(move || {
        let _ = process.wait();
        stopper.stop();
    });
    let (heard, said) = channel();
    std::thread::spawn(move || {
        koyo_daemon::serve(&listener, &stopping, |mut stream| {
            let mut bytes = Vec::new();
            let _ = stream.read_to_end(&mut bytes);
            if !bytes.is_empty() {
                let _ = heard.send(bytes);
            }
        });
        drop(lock);
    });
    said
}

/// After an update, the app meets its own service of the build before, which outlived it: it's
/// known by the build it wrote before a word is said to it, stopped, and this build's answers
/// the next client.
#[test]
fn the_own_service_of_another_build_is_known_by_its_version_file_and_replaced() {
    let host = Host::new();
    let said = service_of_another_build(host.own.dir());
    let met = host.own.client("1.0.0");
    assert!(
        matches!(&met, Err(ClientError::OtherBuild(which)) if which.contains("daemon 52")),
        "{met:?}"
    );
    host.own.make_current().unwrap();
    host.client().projects().unwrap();
    let written = std::fs::read_to_string(host.own.dir().daemon().version()).unwrap();
    assert!(written.starts_with(&format!("daemon {DAEMON_VERSION}\n")), "{written}");
    assert!(said.recv_timeout(WAIT).is_err(), "the client spoke to it");
}
