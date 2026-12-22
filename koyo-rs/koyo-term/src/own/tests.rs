use std::path::Path;

use koyo_term_control::{ClientError, DaemonCommand, OwnDaemon, TermDir};
use koyo_term_session::test_host::Host;
use koyo_term_session::{Presence, TermClient};

use super::OwnTerminals;

/// The app's own daemon must be this build's: one of another build is turned away, which
/// `OwnTerminals` replaces, where a host's client takes it as it is.
#[test]
fn the_own_daemon_of_another_build_is_turned_away() {
    let dir = TermDir::at(Path::new(env!("CARGO_MANIFEST_DIR")).join("../target/own-build"));
    std::fs::create_dir_all(dir.root()).unwrap();
    let _ = std::fs::remove_file(dir.socket());
    let (host, _) = Host::new("");
    host.listen(&dir.socket()).unwrap();
    let own = OwnTerminals::new(
        OwnDaemon::new(dir.clone(), DaemonCommand::binary("koyo")),
        "1.0.0",
    );
    let asked = (own.client.connection_now()).and_then(|session| session.list_terminals(None));
    assert!(
        matches!(asked, Err(ClientError::OtherBuild(_))),
        "{asked:?}"
    );
    assert_eq!(own.client.presence(), Presence::OtherBuild);
    let socket = dir.socket();
    let hosts = TermClient::over(move || koyo_daemon::connect(&socket), "1.0.0");
    let listed = hosts.connection_now().and_then(|session| session.list_terminals(None));
    assert!(listed.is_ok_and(|terminals| terminals.is_empty()));
    let _ = std::fs::remove_file(dir.socket());
}

/// A client that stopped its own daemon for good starts it no more: what's asked after finds
/// it offline, and nothing is made on disk.
#[test]
fn a_client_that_stopped_its_daemon_starts_it_no_more() {
    let folder = std::env::current_dir()
        .unwrap()
        .join("target/no-such-daemon");
    let own = OwnTerminals::new(
        OwnDaemon::new(TermDir::at(&folder), DaemonCommand::binary("koyo")),
        "1.0.0",
    );
    own.shutdown().unwrap();
    let asked = (own.client.connection_now()).and_then(|session| session.list_terminals(None));
    assert!(matches!(asked, Err(ClientError::Offline(_))), "{asked:?}");
    assert!(!folder.exists());
}
