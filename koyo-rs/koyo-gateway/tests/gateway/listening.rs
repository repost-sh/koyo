//! A gateway alone (`docs/remote.md` 5.1): one on loopback is a pool of one, its key kept to its
//! user; one whose port is taken says so and shows no code, and isn't a main machine for one it
//! couldn't show.

use std::time::Duration;

use koyo_gateway_control::harness_role::{self, HarnessRole};
use koyo_gateway_control::{Listening, Member};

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
    let minted = beside.client().mint_code(Duration::from_secs(60), true);
    assert!(
        matches!(
            &minted,
            Err(koyo_gateway_control::ClientError::Failed(
                koyo_gateway_control::Failure::Failed(_)
            ))
        ),
        "a gateway that listens nowhere minted {minted:?}"
    );
    assert_eq!(harness_role::read(&beside.dir).unwrap(), HarnessRole::Neither);
}
