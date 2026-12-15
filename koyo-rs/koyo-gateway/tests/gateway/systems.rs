//! The system and the build each device says in its entry: kept by the pool while the device is
//! away, and passed on to a device that joins then.

use koyo_gateway_control::{Build, DeviceId, Entry, Pool, System};

use super::{Host, wait_until};

/// The pool `host` keeps in its file.
fn saved(host: &Host) -> Pool {
    serde_json::from_str(&std::fs::read_to_string(host.dir.pool()).unwrap()).unwrap()
}

/// The system `host` lists `device` with, and whether it lists it connected.
fn listed(host: &Host, device: DeviceId) -> (System, bool) {
    let member = host.member(device).unwrap();
    (member.system, member.connected)
}

/// The build a test's gateway runs: this crate's version, and the commit the checkout is at.
fn ours() -> Build {
    Build {
        release: env!("CARGO_PKG_VERSION").parse().unwrap(),
        commit: env!("KOYO_COMMIT").parse().unwrap(),
    }
}

#[test]
fn a_members_system_and_build_are_kept_while_it_is_away_and_reach_a_device_that_joins_then() {
    let alpha = Host::start("alpha");
    let beta = Host::start("beta");
    beta.join(&alpha);
    alpha.linked(&beta);
    let key = beta.device();
    assert_eq!(listed(&alpha, key), (System::THIS, true));

    beta.stop();
    wait_until("alpha sees beta away", || !listed(&alpha, key).1);
    assert_eq!(
        listed(&alpha, key),
        (System::THIS, false),
        "kept while away"
    );
    let kept = saved(&alpha).member(&key).cloned().unwrap();
    assert_eq!(
        (kept.system(), kept.build()),
        (System::THIS, &ours()),
        "and in the pool's file"
    );

    let gamma = Host::start("gamma");
    gamma.join(&alpha);
    assert_eq!(
        listed(&gamma, key),
        (System::THIS, false),
        "a device that joined while beta was away knows its system"
    );
    assert_eq!(
        saved(&gamma).member(&key).map(Entry::build),
        Some(&ours()),
        "and its build"
    );
}
