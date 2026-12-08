//! Codes (`docs/remote.md` 4, Joining): once, for their lifetime, and a few wrong tries end them.

use std::time::Duration;

use koyo_gateway_control::{Client, ClientError, Code, Failure, Refusal, Secret};

use super::{Host, wrong_secret};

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
    let code = alpha.code();
    assert_eq!(join(&mut beta.client(), &code, code.secret).unwrap(), 2);
    let again = join(&mut gamma.client(), &code, code.secret);
    assert!(refused(&again), "a spent code worked again: {again:?}");
    if let Err(error) = again {
        assert_eq!(error.to_string(), "That code didn't work.");
    }
    assert_eq!(gamma.members().len(), 1);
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
    let code = alpha.client().mint_code(Duration::ZERO, false).unwrap();
    let late = join(&mut beta.client(), &code, code.secret);
    assert!(refused(&late), "an expired code worked: {late:?}");
}
