//! Codes (`docs/remote.md` 4, Joining): once, for their lifetime, a member's presenting one too,
//! and a few wrong tries end them; the feed says the device each admitted.

use std::time::Duration;

use koyo_gateway_control::{Admitted, Client, ClientError, Code, Failure, Refusal, Secret};

use super::{Feed, Host, wrong_secret};

fn refused<T>(joined: &Result<T, ClientError>) -> bool {
    matches!(
        joined,
        Err(ClientError::Failed(Failure::Refused(Refusal::CodeRefused)))
    )
}

fn join(client: &mut Client, code: &Code, secret: Secret) -> Result<usize, ClientError> {
    client
        .join(code.address, secret, false)
        .map(|joined| joined.members)
}

#[test]
fn a_code_admits_one_device_once() {
    let alpha = Host::start("alpha");
    let beta = Host::start("beta");
    let gamma = Host::start("gamma");
    let mut feed = Feed::of(&alpha);
    let code = alpha.code();
    assert_eq!(join(&mut beta.client(), &code, code.secret).unwrap(), 2);
    let admitted = Admitted {
        code: code.id,
        device: beta.device(),
        joined: true,
    };
    feed.until("the code's admission of beta", |snapshot| snapshot.admitted == [admitted]);
    let again = join(&mut gamma.client(), &code, code.secret);
    assert!(refused(&again), "a spent code worked again: {again:?}");
    if let Err(error) = again {
        assert_eq!(error.to_string(), "That code didn't work.");
    }
    assert_eq!(gamma.members().len(), 1);
}

/// A member that presents a code, as a host added again does (`docs/cloud.md` 6.6), is admitted
/// as the member it is and spends the code, and the feed says the code admitted it; the code
/// presented again is refused.
#[test]
fn a_member_presenting_a_code_spends_it_and_the_feed_says_it_admitted_the_member() {
    let alpha = Host::start("alpha");
    let beta = Host::start("beta");
    beta.join(&alpha);
    let mut feed = Feed::of(&alpha);
    let code = alpha.code();
    let mut beta_client = beta.client();
    assert_eq!(join(&mut beta_client, &code, code.secret).unwrap(), 2);
    let admitted = Admitted {
        code: code.id,
        device: beta.device(),
        joined: false,
    };
    feed.until("the code's admission of the member", |snapshot| {
        snapshot.admitted.last() == Some(&admitted)
    });
    let again = join(&mut beta_client, &code, code.secret);
    assert!(refused(&again), "a code the member spent worked again: {again:?}");
}

#[test]
fn a_wrong_code_is_refused_and_a_few_end_the_code() {
    let alpha = Host::start("alpha");
    let beta = Host::start("beta");
    let first = alpha.code();
    let wrong = wrong_secret(&[first.secret]);
    let mut beta_client = beta.client();
    let missed = join(&mut beta_client, &first, wrong);
    assert!(refused(&missed), "a wrong code was taken: {missed:?}");
    assert_eq!(
        join(&mut beta_client, &first, first.secret).unwrap(),
        2,
        "one wrong try ended the code"
    );
}

#[test]
fn an_expired_code_is_refused() {
    let alpha = Host::start("alpha");
    let beta = Host::start("beta");
    let code = alpha.client().mint_code(Duration::ZERO).unwrap();
    let late = join(&mut beta.client(), &code, code.secret);
    assert!(refused(&late), "an expired code worked: {late:?}");
}
