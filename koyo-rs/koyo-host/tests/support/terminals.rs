//! A host's terminal daemon as the tests drive it: started in its folder, reached over its
//! socket, a terminal opened in it whose process runs a while, and the terminals whose process
//! runs.

use std::path::Path;
use std::process::Command;
use std::sync::Arc;

use koyo_term_control::{
    ClientKind, Connection, Hello, Naming, OpenRequest, Place, Program, RequestBody, ResponseBody,
    Selector, Status, TermDir,
};

/// Starts the terminal daemon in `terminals` as `command` runs it.
pub fn start(terminals: &TermDir, command: Command) {
    std::fs::create_dir_all(terminals.root()).unwrap();
    koyo_daemon::start(&terminals.daemon(), command).unwrap();
}

/// A connection to the terminal daemon in `terminals`, which runs.
pub fn connection(terminals: &TermDir) -> Arc<Connection> {
    let stream = koyo_daemon::connect(&terminals.socket()).unwrap();
    let hello = Hello::new(ClientKind::Cli, "test", env!("CARGO_PKG_VERSION"));
    let (tx, _inbox) = koyo_term_control::client::inbox();
    Connection::over(stream, &hello, tx).unwrap().0
}

/// Opens a terminal called `name` in `cwd`, in the terminal daemon in `terminals`, whose process
/// runs a while.
pub fn open(terminals: &TermDir, name: &str, cwd: &Path) {
    let place = Place::Worktree {
        selector: Selector::Current,
        cwd: Some(cwd.to_owned()),
    };
    let request = OpenRequest::new(
        place,
        Naming::Exactly(name.to_owned()),
        Program::Argv {
            program: "/bin/sleep".into(),
            args: vec!["60".into()],
        },
    );
    let opened = connection(terminals).request(RequestBody::Open(request));
    assert!(opened.is_ok(), "{opened:?}");
}

/// The names of the terminals whose process runs in the terminal daemon in `terminals`.
pub fn running(terminals: &TermDir) -> Vec<String> {
    let listed = connection(terminals).request(RequestBody::ListTerminals {
        worktree: None,
        status: None,
    });
    match listed.unwrap() {
        ResponseBody::Terminals { terminals } => (terminals.into_iter())
            .filter(|terminal| terminal.record.status != Status::Exited)
            .map(|terminal| terminal.record.name)
            .collect(),
        other => panic!("{other:?}"),
    }
}
