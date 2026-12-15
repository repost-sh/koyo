//! Codes (DESIGN 3): a code typed or scanned joins, once, for its lifetime, a member's join again
//! spending it too, and the feed says the device each admitted; a gateway shows one at a time, so
//! a new code ends the last; and a source's wrong tries cost it the code after three, which stays
//! for everyone else. Every test device here calls from 127.0.0.1, one source: that every source
//! together ends a code after 100 tries is the codes' own test (`codes::tests`).

use std::time::Duration;

use koyo_gateway_control::{JoinCode, Signer as _};
use koyo_pool_api::failure::ErrorCode;
use koyo_pool_api::joining::{JoinError, Joined};
use koyo_pool_api::local::Admitted;

use super::by_hand::Device;
use super::{Feed, Host, wrong_secret};

/// Whether a join was refused for its code.
fn refused(joined: &Result<Joined, JoinError>) -> bool {
    matches!(joined, Err(JoinError::Refused(failure)) if failure.code == ErrorCode::CodeRefused)
}

#[test]
fn a_typed_code_and_a_scanned_one_join() {
    let alpha = Host::start("alpha");
    let typed = JoinCode::typed(&alpha.code().to_string()).unwrap();
    let phone = Device::new();
    let joined = phone.join_at(typed.address, typed.secret).unwrap();
    assert!(
        joined.joined,
        "the typed code's joiner wasn't told it joined"
    );
    let scanned: JoinCode = format!("{:#}", alpha.code()).parse().unwrap();
    let pad = Device::new();
    let joined = pad.join_at(scanned.address, scanned.secret).unwrap();
    assert!(joined.joined);
    assert_eq!(
        joined.pool.members().count(),
        3,
        "the scanned code's joiner has a pool of its own"
    );
    for device in [phone.device(), pad.device()] {
        assert!(alpha.member(device).is_some());
    }
}

#[test]
fn a_code_admits_one_device_once() {
    let alpha = Host::start("alpha");
    let mut feed = Feed::of(&alpha);
    let code = alpha.code();
    feed.until("the code shown", |snapshot| snapshot.code == Some(code.id));
    let phone = Device::new();
    phone.join_at(code.address, code.secret).unwrap();
    let admitted = Admitted {
        code: code.id,
        device: phone.device(),
        joined: true,
    };
    feed.until("the code's admission of the phone", |snapshot| {
        snapshot.admitted == [admitted] && snapshot.code.is_none()
    });
    let again = Device::new().join_at(code.address, code.secret);
    assert!(refused(&again), "a spent code worked again: {again:?}");
    if let Err(error) = again {
        assert_eq!(error.to_string(), "That code didn't work.");
    }
}

/// A member that joins again, as a host added again does, is admitted as the member it is and
/// spends the code, and the feed says the code admitted it; the code tried again is refused.
#[test]
fn a_member_joining_again_spends_the_code_and_the_feed_says_it_admitted_the_member() {
    let alpha = Host::start("alpha");
    let beta = Host::start("beta");
    beta.join(&alpha);
    let mut feed = Feed::of(&alpha);
    let code = alpha.code();
    let joined = beta
        .client()
        .join(code.address, code.secret, false)
        .unwrap();
    assert_eq!(joined.members, 2);
    assert!(!joined.joined, "a member joining again was told it joined");
    let admitted = Admitted {
        code: code.id,
        device: beta.device(),
        joined: false,
    };
    feed.until("the code's admission of the member", |snapshot| {
        snapshot.admitted.last() == Some(&admitted)
    });
    let again = beta.client().join(code.address, code.secret, false);
    assert!(
        again.is_err_and(|failure| failure.code == ErrorCode::CodeRefused),
        "a code the member spent worked again"
    );
}

#[test]
fn a_source_out_of_tries_is_refused_the_code_which_stays_shown() {
    let alpha = Host::start("alpha");
    let code = alpha.code();
    let wrong = wrong_secret(&[code.secret]);
    for _ in 0..3 {
        let missed = Device::new().join_at(code.address, wrong);
        assert!(refused(&missed), "a wrong code was taken: {missed:?}");
    }
    let late = Device::new().join_at(code.address, code.secret);
    assert!(refused(&late), "a source out of tries got in: {late:?}");
    assert_eq!(
        Feed::of(&alpha).last.code,
        Some(code.id),
        "a source's tries ended the code"
    );
    assert_eq!(alpha.members().len(), 1);
}

#[test]
fn a_new_code_ends_the_last() {
    let alpha = Host::start("alpha");
    let first = alpha.code();
    let second = alpha.code();
    let ended = Device::new().join_at(first.address, first.secret);
    assert!(
        refused(&ended),
        "the code before the last still worked: {ended:?}"
    );
    let joined = Device::new().join_at(second.address, second.secret);
    assert!(joined.is_ok_and(|joined| joined.joined));
}

#[test]
fn an_expired_code_is_refused() {
    let alpha = Host::start("alpha");
    let code = alpha.client().mint_code(Duration::ZERO).unwrap();
    let late = Device::new().join_at(code.address, code.secret);
    assert!(refused(&late), "an expired code worked: {late:?}");
}
