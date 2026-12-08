//! Keys proven both ways (`docs/remote.md` 5.3), and who is refused.

use std::io::Read as _;
use std::net::TcpListener;
use std::sync::Arc;
use std::sync::mpsc::channel;

use koyo_gateway_control::framing::FrameError;
use koyo_gateway_control::{ClientError, DialError, Failure, Intent, Refusal, Service};

use super::by_hand::{Device, Held};
use super::{Host, WAIT};

#[test]
fn keys_are_proven_both_ways_and_a_wrong_key_is_refused() {
    let alpha = Host::start("alpha");
    let beta = Host::start("beta");
    beta.join(&alpha);
    alpha.linked(&beta);

    let impostor = Device::claiming(beta.device());
    let (mut stream, called) = impostor.call(alpha.address(), impostor.control(), None);
    assert!(
        matches!(called, Err(DialError::Refused(Refusal::BadProof))),
        "a device claiming beta's key was let in: {called:?}"
    );
    assert_eq!(stream.read(&mut [0u8; 16]).unwrap(), 0, "the call went on");

    let port = beta.address().port();
    let beta_key = beta.device();
    beta.stop();
    let delta = Host::new("delta");
    delta.launch(port);
    let reached = alpha.client().open(beta_key, Service::Terminals);
    match reached {
        Err(ClientError::Failed(Failure::WrongKey { expected, found })) => {
            assert_eq!((expected, found), (beta_key, delta.device()));
        }
        Err(other) => panic!("another device at beta's address wasn't caught: {other}"),
        Ok(_) => panic!("another device at beta's address was taken for beta"),
    }
}

#[test]
fn a_caller_not_in_the_pool_is_told_so_and_nothing_more() {
    let alpha = Host::start("alpha");
    let stranger = Device::new();
    for intent in [stranger.control(), Intent::Service(Service::Terminals)] {
        let (mut stream, called) = stranger.call(alpha.address(), intent, None);
        assert!(
            matches!(called, Err(DialError::Refused(Refusal::NotInPool))),
            "a stranger calling for {intent:?} was answered {called:?}"
        );
        assert_eq!(stream.read(&mut [0u8; 16]).unwrap(), 0, "the call went on");
    }
    assert_eq!(alpha.members().len(), 1);
}

#[test]
fn a_caller_refuses_a_host_whose_proof_doesnt_verify_and_proves_nothing_to_it() {
    let alpha = Host::start("alpha");
    let beta = Host::start("beta");
    beta.join(&alpha);
    alpha.linked(&beta);
    let beta_key = beta.device();
    let address = beta.address();
    beta.stop();
    let listener = TcpListener::bind(address).unwrap();
    let impostor = Arc::new(Device::claiming(beta_key));
    let (told, after) = channel();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let impostor = Arc::clone(&impostor);
            let told = told.clone();
            std::thread::spawn(move || {
                stream.set_read_timeout(Some(WAIT)).unwrap();
                let _ = told.send(Held::over(stream).and_then(|held| held.prove(&impostor)));
            });
        }
    });

    let reached = alpha.client().open(beta_key, Service::Terminals);
    assert!(
        matches!(&reached, Err(ClientError::Failed(Failure::Failed(detail))) if detail.contains("didn't prove")),
        "a host that didn't prove beta's key was taken for it: {:?}",
        reached.map(drop)
    );
    let proved = after.recv_timeout(WAIT).unwrap();
    assert!(
        matches!(proved, Err(FrameError::Closed)),
        "alpha went on with a host that didn't prove its key: {proved:?}"
    );
    for proved in after.try_iter() {
        assert!(matches!(proved, Err(FrameError::Closed)), "{proved:?}");
    }
}
