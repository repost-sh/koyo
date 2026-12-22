//! A host's terminal daemon as the tests drive it: started in its folder, reached over its
//! socket, a terminal opened in it whose process runs a while, and the terminals whose process
//! runs.

use std::path::Path;
use std::process::Command;
use std::sync::Arc;

use koyo_term_control::{
    ClientKind, Connection, Handle, Hello, OpenRequest, Place, Program, Selector, Status, TermDir,
};

/// Starts the terminal daemon in `terminals` as `command` runs it.
pub fn start(terminals: &TermDir, command: Command) {
    std::fs::create_dir_all(terminals.root()).unwrap();
    koyo_daemon::start(&terminals.daemon(), command).unwrap();
}

/// A session with the terminal daemon in `terminals`, which runs.
pub fn connection(terminals: &TermDir) -> Arc<Connection> {
    let hello = Hello::new(ClientKind::App, "test", env!("CARGO_PKG_VERSION"));
    let stream = koyo_daemon::connect(&terminals.socket()).unwrap();
    Connection::on(stream, &hello).unwrap().0
}

/// Opens a terminal in `cwd`, in the terminal daemon in `terminals`, whose process runs a while,
/// `/bin/sleep 60`, which it's called: its handle.
pub fn open(terminals: &TermDir, cwd: &Path) -> Handle {
    let place = Place::Worktree {
        selector: Selector::Current,
        cwd: Some(cwd.to_owned()),
    };
    let request = OpenRequest::new(
        place,
        Program::Argv {
            program: "/bin/sleep".into(),
            args: vec!["60".into()],
        },
    );
    connection(terminals).open(&request).unwrap().handle
}

/// The handles of the terminals whose process runs in the terminal daemon in `terminals`.
pub fn running(terminals: &TermDir) -> Vec<Handle> {
    let listed = connection(terminals).list_terminals(None).unwrap();
    (listed.into_iter())
        .filter(|terminal| terminal.record.status != Status::Exited)
        .map(|terminal| terminal.record.handle)
        .collect()
}
