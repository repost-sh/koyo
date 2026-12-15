//! Both halves of a join run against each other in one process, each over a channel standing for
//! the call's stream, and against a joiner or a host the test plays itself.

use std::net::SocketAddr;
use std::sync::{Arc, Mutex};

use tokio_stream::wrappers::ReceiverStream;

use super::*;
use crate::device::{KeyPair, Signer as _, random};
use crate::pool::Entry;
use crate::pool::tests::describing;
use crate::system::System;

fn anywhere(_: IpAddr) -> bool {
    true
}

/// A device of the test's, with its pool of one: itself.
struct Device {
    key: KeyPair,
    pool: Pool,
}

impl Device {
    fn new(name: &str, address: Option<SocketAddr>, system: System) -> Device {
        let key = KeyPair::from_seed(&random().unwrap()).unwrap();
        let entry = Entry::signed(&key, describing(name, address, system), 1);
        let pool = Pool::of_one(key.device(), entry);
        Device { key, pool }
    }

    fn host() -> Device {
        Device::new(
            "studio",
            Some(SocketAddr::from(([100, 64, 0, 1], 6278))),
            System::MacOs,
        )
    }

    fn phone() -> Device {
        Device::new("phone", None, System::Ios)
    }
}

fn session(joiner: &Device, host: &Device, exporter: [u8; 32]) -> Session {
    Session {
        joiner: joiner.key.device(),
        host: host.key.device(),
        exporter,
    }
}

fn secret(digits: &str) -> Secret {
    digits.parse().unwrap()
}

/// How each try of the host's code ended, in turn: whether the joiner proved it.
#[derive(Clone, Default)]
struct Tries(Arc<Mutex<Vec<bool>>>);

impl Tries {
    fn of(&self, secret: Secret) -> Attempt {
        let tries = Arc::clone(&self.0);
        Attempt::new(secret, move |right| tries.lock().unwrap().push(right))
    }

    fn ended(&self) -> Vec<bool> {
        self.0.lock().unwrap().clone()
    }
}

/// What a join run in full came to at both ends, and what the joiner sent.
struct Ran {
    joiner: Result<Joined, JoinError>,
    host: Result<Joined, Status>,
    sent: Vec<pb::JoinRequest>,
}

/// A joiner with `typed` joining `host`, whose code is `shown`, over channels that keep what the
/// joiner sent: the joiner in `joining`, the host in `hosting`, the sessions as each end has it.
fn run(
    phone: &Device,
    host: &Device,
    typed: &str,
    shown: &str,
    exporters: [[u8; 32]; 2],
) -> (Ran, Tries) {
    let tries = Tries::default();
    let shown = secret(shown);
    let joining = session(phone, host, exporters[0]);
    let hosting = session(phone, host, exporters[1]);
    let (to_relay, mut from_joiner) = mpsc::channel(4);
    let (to_host, at_host) = mpsc::channel(4);
    let (answers, at_joiner) = mpsc::channel(4);
    let runtime = koyo_rpc::runtime().unwrap();
    let (joining_came_to, hosting_came_to, sent) = runtime.block_on(async {
        let relay = async move {
            let mut sent = Vec::new();
            while let Some(request) = from_joiner.recv().await {
                sent.push(Clone::clone(&request));
                if to_host.send(Ok(request)).await.is_err() {
                    break;
                }
            }
            sent
        };
        let take_in = |theirs: Pool| {
            let mut pool = host.pool.clone();
            let fresh = !pool.is_member(&phone.key.device());
            pool.merge(&theirs, &anywhere).unwrap();
            Ok(Joined {
                pool,
                joined: fresh,
            })
        };
        let hosting = host_and_hang_up(
            &hosting,
            || Some(tries.of(shown)),
            take_in,
            at_host,
            answers,
        );
        let joining = join(
            &joining,
            secret(typed),
            phone.pool.clone(),
            &anywhere,
            to_relay,
            ReceiverStream::new(at_joiner),
        );
        tokio::join!(joining, hosting, relay)
    });
    (
        Ran {
            joiner: joining_came_to,
            host: hosting_came_to,
            sent,
        },
        tries,
    )
}

/// The host's half, over `requests` as they come, its answers on `answers`, which it lets go of
/// once it's done, as the call ends then.
async fn host_and_hang_up(
    session: &Session,
    start: impl FnOnce() -> Option<Attempt>,
    take_in: impl FnOnce(Pool) -> Result<Joined, Failure>,
    requests: mpsc::Receiver<Result<pb::JoinRequest, Status>>,
    answers: mpsc::Sender<Result<pb::JoinResponse, Status>>,
) -> Result<Joined, Status> {
    host(
        session,
        start,
        take_in,
        &anywhere,
        ReceiverStream::new(requests),
        &answers,
    )
    .await
}

fn refused_code(joined: &Result<Joined, JoinError>) -> Option<ErrorCode> {
    match joined {
        Err(JoinError::Refused(failure)) => Some(failure.code.clone()),
        _ => None,
    }
}

#[test]
fn the_right_code_joins_and_pins_both_keys() {
    let (host, phone) = (Device::host(), Device::phone());
    let (ran, tries) = run(&phone, &host, "48219937", "48219937", [[7; 32]; 2]);
    let joined = ran.joiner.unwrap();
    assert!(joined.joined);
    let theirs = joined.pool.member(&host.key.device()).unwrap();
    assert!(
        theirs.holds_for(&host.key.device(), &anywhere),
        "the host the session proved"
    );
    assert!(
        joined.pool.is_member(&phone.key.device()),
        "the joiner is in the pool it got"
    );
    let hosted = ran.host.unwrap();
    assert!(
        hosted
            .pool
            .member(&phone.key.device())
            .is_some_and(|entry| entry.holds_for(&phone.key.device(), &anywhere))
    );
    assert_eq!(tries.ended(), vec![true], "the code is spent");
}

#[test]
fn a_wrong_code_is_refused_at_the_host_s_check_and_costs_a_try() {
    let (host, phone) = (Device::host(), Device::phone());
    let (ran, tries) = run(&phone, &host, "48219930", "48219937", [[7; 32]; 2]);
    assert_eq!(refused_code(&ran.joiner), Some(ErrorCode::CodeRefused));
    assert_eq!(ran.host.unwrap_err().code(), tonic::Code::PermissionDenied);
    assert_eq!(tries.ended(), vec![false]);
    assert!(
        !ran.sent
            .iter()
            .any(|request| matches!(request.step, Some(Asked::Pool(_)))),
        "the joiner's pool went to a host that didn't prove the code"
    );
}

#[test]
fn a_relay_between_two_sessions_fails_both_confirmations() {
    let (host, phone) = (Device::host(), Device::phone());
    let (ran, tries) = run(&phone, &host, "48219937", "48219937", [[7; 32], [8; 32]]);
    assert_eq!(
        refused_code(&ran.joiner),
        Some(ErrorCode::CodeRefused),
        "the host's check"
    );
    assert_eq!(tries.ended(), vec![false]);

    let (joining, relayed) = (
        session(&phone, &host, [7; 32]),
        session(&phone, &host, [8; 32]),
    );
    let (requests, mut at_host) = mpsc::channel::<pb::JoinRequest>(4);
    let (answers, at_joiner) = mpsc::channel(4);
    let knowing = async move {
        let Some(Asked::Spake(theirs)) = at_host.recv().await.unwrap().step else {
            panic!("the joiner opened with another step");
        };
        let (spake, ours) = Spake2::<Ed25519Group>::start_b(
            &password(secret("48219937")),
            &joiner_identity(&relayed),
            &host_identity(&relayed),
        );
        let run = Run::new(&spake.finish(&theirs).unwrap(), &relayed, &theirs, &ours).unwrap();
        let said = |step| Ok(pb::JoinResponse { step: Some(step) });
        answers
            .send(said(Answered::Spake(ours.into())))
            .await
            .unwrap();
        let _confirm = at_host.recv().await;
        let confirm = run.confirmation(Side::Host).into();
        answers
            .send(said(Answered::Confirm(confirm)))
            .await
            .unwrap();
        at_host.recv().await
    };
    let answers = ReceiverStream::new(at_joiner);
    let pool = phone.pool;
    let joining = join(
        &joining,
        secret("48219937"),
        pool,
        &anywhere,
        requests,
        answers,
    );
    let (joined, pool_sent) = koyo_rpc::runtime()
        .unwrap()
        .block_on(async { tokio::join!(joining, knowing) });
    assert!(
        matches!(joined, Err(JoinError::BadProof)),
        "the host's confirmation, under another exporter, was taken"
    );
    assert!(
        pool_sent.is_none(),
        "the joiner's pool went to a host whose confirmation was wrong"
    );
}

#[test]
fn a_replayed_spake_message_fails_the_host_s_check() {
    let (host, phone) = (Device::host(), Device::phone());
    let (ran, _) = run(&phone, &host, "48219937", "48219937", [[7; 32]; 2]);
    assert!(ran.joiner.is_ok());
    let tries = Tries::default();
    let hosting = session(&phone, &host, [7; 32]);
    let (requests, at_host) = mpsc::channel(4);
    let (answers, mut at_replayer) = mpsc::channel::<Result<pb::JoinResponse, Status>>(4);
    let replaying = async move {
        for step in ran.sent.into_iter().take(2) {
            requests.send(Ok(step)).await.unwrap();
            if at_replayer.recv().await.unwrap().is_err() {
                return;
            }
        }
    };
    let take_in = |_: Pool| -> Result<Joined, Failure> { panic!("a replay was taken in") };
    let hosted = host_and_hang_up(
        &hosting,
        || Some(tries.of(secret("48219937"))),
        take_in,
        at_host,
        answers,
    );
    let (hosted, ()) = koyo_rpc::runtime()
        .unwrap()
        .block_on(async { tokio::join!(hosted, replaying) });
    assert_eq!(hosted.unwrap_err().code(), tonic::Code::PermissionDenied);
    assert_eq!(tries.ended(), vec![false]);
}

#[test]
fn a_joiner_that_stops_after_the_host_s_message_costs_a_try() {
    let (host, phone) = (Device::host(), Device::phone());
    let tries = Tries::default();
    let hosting = session(&phone, &host, [7; 32]);
    let (requests, at_host) = mpsc::channel(4);
    let (answers, mut at_joiner) = mpsc::channel::<Result<pb::JoinResponse, Status>>(4);
    let stopping = async move {
        let (_spake, ours) = Spake2::<Ed25519Group>::start_a(
            &password(secret("48219937")),
            &joiner_identity(&hosting),
            &host_identity(&hosting),
        );
        let step = Some(Asked::Spake(ours.into()));
        requests.send(Ok(pb::JoinRequest { step })).await.unwrap();
        let answered = at_joiner.recv().await.unwrap().unwrap();
        assert!(matches!(answered.step, Some(Answered::Spake(_))));
        drop(requests);
    };
    let take_in = |_: Pool| -> Result<Joined, Failure> { panic!("a stopped join was taken in") };
    let hosted = host_and_hang_up(
        &hosting,
        || Some(tries.of(secret("48219937"))),
        take_in,
        at_host,
        answers,
    );
    let (hosted, ()) = koyo_rpc::runtime()
        .unwrap()
        .block_on(async { tokio::join!(hosted, stopping) });
    assert!(hosted.is_err());
    assert_eq!(
        tries.ended(),
        vec![false],
        "the run started, and counts as a wrong try"
    );
}
