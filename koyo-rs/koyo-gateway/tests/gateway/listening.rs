//! A gateway alone (`docs/remote.md` 5.1): one on loopback is a pool of one, its key kept to its
//! user; one whose port is taken says so and shows no code; one on no network, as a client starts
//! it while remote access is off, listens nowhere, shows no code, calls no one and keeps nothing
//! awake.

use std::time::Duration;

use koyo_gateway_control::{ClientError, Failure, Listening, Member, System};

use super::Host;

#[test]
fn a_gateway_listens_on_loopback_and_is_a_pool_of_one() {
    let alpha = Host::start("alpha");
    let client = alpha.client();
    assert_eq!(
        client.welcome().version,
        koyo_gateway_control::DAEMON_VERSION
    );
    assert_eq!(client.welcome().release, env!("CARGO_PKG_VERSION"));
    let status = alpha.status();
    assert_eq!(status.name, "alpha");
    assert!(alpha.address().ip().is_loopback());
    assert_eq!(
        alpha.members(),
        vec![Member {
            device: status.device,
            name: "alpha".into(),
            address: Some(alpha.address()),
            system: Some(System::THIS),
            connected: false,
            this_device: true,
            behind: None,
        }]
    );
    let key = std::fs::metadata(alpha.dir.key()).unwrap();
    assert_eq!(
        std::os::unix::fs::PermissionsExt::mode(&key.permissions()) & 0o777,
        0o600
    );
}

#[test]
fn a_gateway_whose_port_is_taken_says_so_and_shows_no_code() {
    let alpha = Host::start("alpha");
    let beside = Host::new("beside");
    beside.launch(alpha.address().port());
    assert!(
        matches!(beside.status().listening, Listening::Failed(_)),
        "a second gateway on a taken port claims to listen"
    );
    let minted = beside.client().mint_code(Duration::from_secs(60));
    assert!(
        matches!(&minted, Err(ClientError::Failed(Failure::Failed(_)))),
        "a gateway that listens nowhere minted {minted:?}"
    );
}

#[test]
fn a_gateway_on_no_network_listens_nowhere_shows_no_code_and_calls_no_one() {
    let alpha = Host::start("alpha");
    let off = Host::off("off");
    let status = off.status();
    assert_eq!(status.listening, Listening::Off);
    assert_eq!(status.stay_awake, None);
    let off_here = |result: Result<(), ClientError>| {
        matches!(result, Err(ClientError::Failed(Failure::Off)))
    };
    let minted = off.client().mint_code(Duration::from_secs(60)).map(drop);
    assert!(off_here(minted), "it showed a code");
    let code = alpha.code();
    let joined = off.client().join(code.address, code.secret, false).map(drop);
    assert!(off_here(joined), "it called alpha");
    assert_eq!(alpha.members().len(), 1, "alpha heard from it");
    assert!(off_here(off.client().stay_awake(true)), "it keeps the Mac awake");
}
