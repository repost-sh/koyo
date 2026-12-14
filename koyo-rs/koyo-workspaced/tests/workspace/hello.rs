//! The service's build, which it writes beside its socket before it listens, for a client to
//! read before it says a word to it (`OwnWorkspace`): a client of a release whose call the
//! service lacks is told it's behind by the call's own answer (`koyo-workspace-api`'s tests).

use koyo_workspace_control::DAEMON_VERSION;

use crate::Host;

#[test]
fn the_service_writes_its_build_and_release_beside_its_socket() {
    let host = Host::new();
    host.client().projects().unwrap();
    let written = std::fs::read_to_string(host.own.dir().daemon().version()).unwrap();
    assert_eq!(
        written,
        format!(
            "daemon {DAEMON_VERSION}\nrelease {}\n",
            env!("CARGO_PKG_VERSION")
        )
    );
}
