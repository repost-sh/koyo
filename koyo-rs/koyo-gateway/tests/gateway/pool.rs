//! The pool across gateways (DESIGN 2.2, 8.4): joining merges two pools, and the gateways then
//! exchange the pool both ways until they agree, each connected to every other; a removal that
//! can't be saved changes nothing; a removed key can't join again, and leaves the code it tried
//! for another; and a member that moves is found where it is.

use koyo_gateway_control::Signer as _;
use koyo_pool_api::failure::ErrorCode;
use koyo_pool_api::joining::JoinError;

use super::by_hand::Device;
use super::{Host, free_port, wait_until};

/// Whether every host of `hosts` counts `count` members and is connected to every other.
fn agree(hosts: &[&Host], count: usize) -> bool {
    hosts.iter().all(|host| {
        host.members().len() == count
            && hosts
                .iter()
                .filter(|other| other.dir != host.dir)
                .all(|other| host.connected_to(other))
    })
}

#[test]
fn joining_merges_two_pools_and_the_gateways_converge() {
    let alpha = Host::start("alpha");
    let beta = Host::start("beta");
    let gamma = Host::start("gamma");
    assert_eq!(beta.join(&alpha).members, 2);
    wait_until("alpha and beta agree", || agree(&[&alpha, &beta], 2));
    assert_eq!(gamma.members().len(), 1);

    let joined = gamma.join(&alpha);
    assert_eq!(
        joined.members, 3,
        "the join didn't bring alpha's whole pool"
    );
    assert!(joined.joined, "gamma wasn't told it joined");
    wait_until("all three agree, each connected to both others", || {
        agree(&[&alpha, &beta, &gamma], 3)
    });
    let names: Vec<String> = beta
        .members()
        .into_iter()
        .map(|member| member.name)
        .collect();
    assert_eq!(names.len(), 3);
    for name in ["alpha", "beta", "gamma"] {
        assert!(
            names.iter().any(|known| known == name),
            "beta doesn't know {name}"
        );
    }
}

#[test]
fn a_removal_that_cant_be_saved_fails_and_changes_nothing() {
    let alpha = Host::start("alpha");
    let beta = Host::start("beta");
    beta.join(&alpha);
    let beta_key = beta.device();
    let blocking = alpha.dir.pool().with_extension("json.new");
    std::fs::create_dir(&blocking).unwrap();
    let removed = alpha.client().remove(beta_key);
    assert!(
        removed
            .as_ref()
            .is_err_and(|failure| failure.code == ErrorCode::NotSaved),
        "a removal that couldn't be saved was answered {removed:?}"
    );
    assert!(
        alpha.member(beta_key).is_some(),
        "alpha holds a pool it didn't save"
    );
    std::fs::remove_dir(&blocking).unwrap();
    alpha.client().remove(beta_key).unwrap();
    assert!(alpha.member(beta_key).is_none());
}

#[test]
fn a_removed_key_cannot_join_again_and_leaves_the_code_for_another() {
    let alpha = Host::start("alpha");
    let phone = Device::new();
    phone.join(&alpha);
    alpha.client().remove(phone.device()).unwrap();
    let code = alpha.code();
    let again = phone.join_at(code.address, code.secret);
    assert!(
        matches!(&again, Err(JoinError::Ended(status)) if status.message().contains("removed")),
        "a removed key came back with a new code: {again:?}"
    );
    let stranger = Device::new();
    let joined = stranger.join_at(code.address, code.secret);
    assert!(
        joined.is_ok_and(|joined| joined.joined),
        "the removed key spent the code it tried"
    );
}

#[test]
fn a_member_that_moves_is_found_at_its_new_address() {
    let alpha = Host::start("alpha");
    let beta = Host::start("beta");
    beta.join(&alpha);
    alpha.linked(&beta);
    let beta_key = beta.device();
    let old = beta.address();
    let new_port = free_port();
    assert_ne!(new_port, old.port());
    beta.stop();
    beta.launch(new_port);
    assert_eq!(beta.address().port(), new_port);
    wait_until("alpha sees beta at its new port, connected", || {
        alpha.member(beta_key).is_some_and(|member| {
            member.connected && member.address.is_some_and(|at| at.port() == new_port)
        })
    });
}

#[test]
fn a_gateway_whose_pool_file_is_from_before_entries_signed_their_build_starts_in_no_pool() {
    let alpha = Host::start("alpha");
    let beta = Host::start("beta");
    beta.join(&alpha);
    alpha.linked(&beta);
    let me = alpha.device();
    alpha.stop();
    let path = alpha.dir.pool();
    let mut file: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    let written = file.as_object_mut().unwrap();
    written.remove("format");
    for entry in written["added"].as_object_mut().unwrap().values_mut() {
        entry.as_object_mut().unwrap().remove("build");
    }
    let earlier = file.to_string();
    std::fs::write(&path, &earlier).unwrap();
    alpha.launch(0);
    let members: Vec<_> = alpha.members().into_iter().map(|member| member.device).collect();
    assert_eq!(members, vec![me], "alone, to join its pool again");
    let aside = alpha.dir.root().join("pool.earlier.json");
    assert_eq!(std::fs::read_to_string(aside).unwrap(), earlier);
}
