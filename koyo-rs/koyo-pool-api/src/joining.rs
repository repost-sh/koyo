//! Joining a pool with a code (`koyo.pool.v1.PoolService.Join`): both ends' halves, each over a
//! stream of the other's messages, the joiner's ([`join`]) and the host's whose gateway shows the
//! code ([`host`]). They run in a TLS session whose host key the joiner has no way to know yet:
//! it dialed the code's address pinning none. So the code proves the host to the joiner as much
//! as the joiner to the host, by SPAKE2 on its eight digits: neither end learns anything of a code
//! it doesn't hold, and each run tests one guess, online. The run is bound to its session: SPAKE2's
//! identities are the two keys the session's certificates proved, and the keys each end confirms
//! with are drawn from SPAKE2's and the session's exporter, so a relay between two sessions has two
//! exporters, and the confirmations fail.
//!
//! 1. The joiner sends `spake`, its SPAKE2 message, side A.
//! 2. The host refuses `CODE_REFUSED` when it shows no code, or the joiner's address is out of
//!    tries. Else a try starts, and it sends `spake`, side B.
//! 3. Both draw `K` from SPAKE2, then a key each end confirms with, by HKDF-SHA256 from `K` with
//!    the exporter as salt; and the run's transcript, the SHA-256 of both keys and both messages.
//!    The joiner sends `confirm`, its key's HMAC-SHA256 of the transcript.
//! 4. The host checks it. Wrong, the try is counted and it refuses `CODE_REFUSED`; right, the code
//!    is spent, and it sends its own `confirm`.
//! 5. The joiner checks that. Wrong, it stops: whatever answers at the address didn't know the
//!    code ([`JoinError::BadProof`]). Right, it sends `pool`, its whole pool: only now, so a wrong
//!    host learns nothing.
//! 6. The host takes the pool in, whose entry of the joiner must hold for the key the joiner's
//!    certificate proved, and answers `joined`, its pool as it is now. The joiner takes that pool
//!    only where it holds the host's own entry under the key the host's certificate proved, which
//!    it pins from then on.
//!
//! A run that started, the host having sent its message, and didn't end with a right confirmation
//! counts as a wrong try: refused, stopped, or out of time ([`Attempt`]).
//!
//! SPAKE2 here is the `spake2` crate (`RustCrypto/PAKEs`) on Ed25519, pinned at `=0.4.0`: a risk
//! the owner took on knowingly. The crate has never had an independent audit, and it says it is
//! probably not constant-time; its scalar arithmetic is curve25519-dalek's. An attacker gets one
//! guess an online run, and at most 100 runs a code over Tailscale, as the host's gateway counts
//! them, which no timing makes useful.

#[cfg(test)]
mod tests;

use std::fmt;
use std::net::IpAddr;
use std::time::Duration;

use hkdf::Hkdf;
use hmac::{Hmac, Mac};
use koyo_proto::pool::v1 as pb;
use koyo_proto::pool::v1::join_request::Step as Asked;
use koyo_proto::pool::v1::join_response::Step as Answered;
use koyo_rpc::call::{Invalid, required};
use sha2::{Digest, Sha256};
use spake2::{Ed25519Group, Identity, Password, Spake2};
use tokio::sync::mpsc;
use tokio_stream::{Stream, StreamExt};
use tonic::Status;

use crate::convert::{refusal, refused};
use crate::device::DeviceId;
use crate::failure::{ErrorCode, Failure};
use crate::pool::Pool;
use crate::secret::Secret;

/// How long a join takes at most, either end: the joiner's deadline, and how long a stranger's
/// connection, which carries one join, lasts.
pub const JOIN_WITHIN: Duration = Duration::from_secs(30);

/// The TLS session a join runs in, as both its ends know it: the key each end's certificate
/// proved, and the session's exporter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Session {
    pub joiner: DeviceId,
    pub host: DeviceId,
    pub exporter: [u8; 32],
}

/// What a join came to: the host's pool, and whether the joiner joined with the code, rather
/// than being a member already, as a host added again is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Joined {
    pub pool: Pool,
    pub joined: bool,
}

/// One try of the code a host shows, which its gateway starts for a joiner's run: the code's
/// secret, and what to tell the gateway's codes when the run ends. Spent once the joiner's
/// confirmation is right; dropped unspent, as a run refused, stopped or out of time is, it ends as
/// a wrong try.
pub struct Attempt {
    secret: Secret,
    ended: Option<Box<dyn FnOnce(bool) + Send>>,
}

impl Attempt {
    /// A try of `secret`, whose end `ended` hears: whether the joiner proved the code.
    pub fn new(secret: Secret, ended: impl FnOnce(bool) + Send + 'static) -> Attempt {
        Attempt {
            secret,
            ended: Some(Box::new(ended)),
        }
    }

    fn spend(mut self) {
        if let Some(ended) = self.ended.take() {
            ended(true);
        }
    }
}

impl Drop for Attempt {
    fn drop(&mut self) {
        if let Some(ended) = self.ended.take() {
            ended(false);
        }
    }
}

/// Why a joiner joined nothing.
#[derive(Debug)]
pub enum JoinError {
    /// The host refused, as it says: the code, or the joiner.
    Refused(Failure),
    /// The host's confirmation was wrong: whatever answers at the code's address didn't know the
    /// code.
    BadProof,
    /// The host's pool doesn't hold the host's own entry under the key its certificate proved.
    NotTheHost,
    /// What the host said doesn't read, or came out of its order.
    Invalid(Invalid),
    /// The call ended before the join did: its connection did, or its deadline passed.
    Ended(Status),
}

impl fmt::Display for JoinError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            JoinError::Refused(failure) => write!(f, "{failure}"),
            JoinError::BadProof => f.write_str("That host didn't know the code."),
            JoinError::NotTheHost => {
                f.write_str("the host's pool doesn't hold its own entry under its key")
            }
            JoinError::Invalid(invalid) => write!(f, "the host's answer doesn't read: {invalid}"),
            JoinError::Ended(status) => write!(f, "the join ended: {}", status.message()),
        }
    }
}

impl std::error::Error for JoinError {}

impl From<Invalid> for JoinError {
    fn from(invalid: Invalid) -> Self {
        JoinError::Invalid(invalid)
    }
}

/// Joins the pool of the host at the other end of `session` with `secret`, sending the host
/// `pool`, the joiner's whole pool, its own entry in it, once the host proved the code: the
/// host's pool, its entries taken only at addresses `admits` takes. It sends on `requests` and
/// reads `responses`; returning, it lets go of `requests`, which ends the call's stream.
pub async fn join(
    session: &Session,
    secret: Secret,
    pool: Pool,
    admits: &(dyn Fn(IpAddr) -> bool + Sync),
    requests: mpsc::Sender<pb::JoinRequest>,
    mut responses: impl Stream<Item = Result<pb::JoinResponse, Status>> + Unpin,
) -> Result<Joined, JoinError> {
    let (spake, ours) = Spake2::<Ed25519Group>::start_a(
        &password(secret),
        &joiner_identity(session),
        &host_identity(session),
    );
    ask(&requests, Asked::Spake(ours.clone().into())).await?;
    let Answered::Spake(theirs) = answer(&mut responses).await? else {
        return Err(out_of_order("the host's SPAKE2 message").into());
    };
    let key = spake
        .finish(&theirs)
        .map_err(|error| Invalid(format!("the host's SPAKE2 message doesn't read: {error}")))?;
    let run = Run::new(&key, session, &ours, &theirs).map_err(JoinError::Invalid)?;
    ask(
        &requests,
        Asked::Confirm(run.confirmation(Side::Joiner).into()),
    )
    .await?;
    let Answered::Confirm(confirm) = answer(&mut responses).await? else {
        return Err(out_of_order("the host's confirmation").into());
    };
    if !run.confirms(Side::Host, &confirm) {
        return Err(JoinError::BadProof);
    }
    ask(&requests, Asked::Pool(pool.into())).await?;
    let Answered::Joined(joined) = answer(&mut responses).await? else {
        return Err(out_of_order("the pool joined").into());
    };
    let theirs = Pool::try_from(required(joined.pool, "the pool joined")?)?;
    let said = theirs.member(&session.host);
    if !said.is_some_and(|entry| entry.holds_for(&session.host, admits)) {
        return Err(JoinError::NotTheHost);
    }
    Ok(Joined {
        pool: theirs,
        joined: joined.joined,
    })
}

/// The host's half of a join in `session`: reads the joiner's `requests`, and sends on
/// `responses` each answer and, last, what refused it. A try of the code starts as the joiner's
/// SPAKE2 message comes, as `start` starts it, or none when the code isn't there to try; the
/// joiner's pool, once it proved the code and its entry holds for its key at an address `admits`
/// takes, is taken in by `take_in`, which says what the join came to.
pub async fn host(
    session: &Session,
    start: impl FnOnce() -> Option<Attempt>,
    take_in: impl FnOnce(Pool) -> Result<Joined, Failure>,
    admits: &(dyn Fn(IpAddr) -> bool + Sync),
    mut requests: impl Stream<Item = Result<pb::JoinRequest, Status>> + Unpin,
    responses: &mpsc::Sender<Result<pb::JoinResponse, Status>>,
) -> Result<Joined, Status> {
    let hosted = hosting(session, start, take_in, admits, &mut requests, responses).await;
    if let Err(status) = &hosted {
        let _gone = responses.send(Err(status.clone())).await;
    }
    hosted
}

async fn hosting(
    session: &Session,
    start: impl FnOnce() -> Option<Attempt>,
    take_in: impl FnOnce(Pool) -> Result<Joined, Failure>,
    admits: &(dyn Fn(IpAddr) -> bool + Sync),
    requests: &mut (impl Stream<Item = Result<pb::JoinRequest, Status>> + Unpin),
    responses: &mpsc::Sender<Result<pb::JoinResponse, Status>>,
) -> Result<Joined, Status> {
    let Asked::Spake(theirs) = asked(requests).await? else {
        return Err(out_of_order("the joiner's SPAKE2 message").into());
    };
    let attempt = start().ok_or_else(code_refused)?;
    let (spake, ours) = Spake2::<Ed25519Group>::start_b(
        &password(attempt.secret),
        &joiner_identity(session),
        &host_identity(session),
    );
    let key = spake.finish(&theirs).map_err(|error| {
        Status::from(Invalid(format!(
            "the joiner's SPAKE2 message doesn't read: {error}"
        )))
    })?;
    let run =
        Run::new(&key, session, &theirs, &ours).map_err(|invalid| Status::internal(invalid.0))?;
    answer_with(responses, Answered::Spake(ours.into())).await?;
    let Asked::Confirm(confirm) = asked(requests).await? else {
        return Err(out_of_order("the joiner's confirmation").into());
    };
    if !run.confirms(Side::Joiner, &confirm) {
        return Err(code_refused());
    }
    attempt.spend();
    answer_with(
        responses,
        Answered::Confirm(run.confirmation(Side::Host).into()),
    )
    .await?;
    let Asked::Pool(pool) = asked(requests).await? else {
        return Err(out_of_order("the joiner's pool").into());
    };
    let pool = Pool::try_from(pool)?;
    let said = pool.member(&session.joiner);
    if !said.is_some_and(|entry| entry.holds_for(&session.joiner, admits)) {
        return Err(
            Invalid("the joiner's pool doesn't hold its own entry under its key".into()).into(),
        );
    }
    let joined = take_in(pool).map_err(|failure| refusal(&failure))?;
    let answer = pb::Joined {
        pool: Some(joined.pool.clone().into()),
        joined: joined.joined,
    };
    answer_with(responses, Answered::Joined(answer)).await?;
    Ok(joined)
}

/// The refusal of a code that isn't there to try, or wasn't the one shown.
fn code_refused() -> Status {
    refusal(&Failure::new(
        ErrorCode::CodeRefused,
        "That code didn't work.",
    ))
}

fn out_of_order(what: &str) -> Invalid {
    Invalid(format!("{what} came out of its order"))
}

/// Which end of a join.
#[derive(Clone, Copy)]
enum Side {
    Joiner,
    Host,
}

/// A run's confirmations, the same at both ends once each finished SPAKE2: each end's key, as
/// long as HMAC-SHA256's block, so HMAC takes it as it is, and the transcript both confirm.
struct Run {
    joiner: [u8; 64],
    host: [u8; 64],
    transcript: [u8; 32],
}

impl Run {
    /// The run in `session` whose SPAKE2 gave `key`, the joiner having sent `a` and the host `b`.
    fn new(key: &[u8], session: &Session, a: &[u8], b: &[u8]) -> Result<Run, Invalid> {
        let drawn = Hkdf::<Sha256>::new(Some(&session.exporter), key);
        let mut run = Run {
            joiner: [0; 64],
            host: [0; 64],
            transcript: Sha256::new()
                .chain_update(session.joiner.as_bytes())
                .chain_update(session.host.as_bytes())
                .chain_update(a)
                .chain_update(b)
                .finalize()
                .into(),
        };
        for (info, key) in [
            (b"koyo join joiner".as_slice(), &mut run.joiner),
            (b"koyo join host".as_slice(), &mut run.host),
        ] {
            drawn
                .expand(info, key)
                .map_err(|error| Invalid(format!("a join's key wasn't drawn: {error}")))?;
        }
        Ok(run)
    }

    fn key(&self, side: Side) -> &[u8; 64] {
        match side {
            Side::Joiner => &self.joiner,
            Side::Host => &self.host,
        }
    }

    /// `side`'s HMAC of the transcript.
    fn mac(&self, side: Side) -> Hmac<Sha256> {
        let mut mac = <Hmac<Sha256> as hmac::digest::KeyInit>::new(&(*self.key(side)).into());
        mac.update(&self.transcript);
        mac
    }

    /// `side`'s confirmation.
    fn confirmation(&self, side: Side) -> Vec<u8> {
        self.mac(side).finalize().into_bytes().to_vec()
    }

    /// Whether `confirm` is `side`'s confirmation, checked in constant time.
    fn confirms(&self, side: Side, confirm: &[u8]) -> bool {
        self.mac(side).verify_slice(confirm).is_ok()
    }
}

/// A code's secret as SPAKE2's password: its eight digits in ASCII.
fn password(secret: Secret) -> Password {
    Password::new(secret.digits())
}

fn joiner_identity(session: &Session) -> Identity {
    Identity::new(&[b"koyo joiner ".as_slice(), session.joiner.as_bytes()].concat())
}

fn host_identity(session: &Session) -> Identity {
    Identity::new(&[b"koyo host ".as_slice(), session.host.as_bytes()].concat())
}

/// Sends `step` to the host.
async fn ask(requests: &mpsc::Sender<pb::JoinRequest>, step: Asked) -> Result<(), JoinError> {
    let request = pb::JoinRequest { step: Some(step) };
    requests
        .send(request)
        .await
        .map_err(|_gone| JoinError::Ended(Status::cancelled("the call ended")))
}

/// The host's next step: a refusal is what it says, a status with no `Failure` the call's end.
async fn answer(
    responses: &mut (impl Stream<Item = Result<pb::JoinResponse, Status>> + Unpin),
) -> Result<Answered, JoinError> {
    match responses.next().await {
        Some(Ok(response)) => Ok(required(response.step, "the host's step")?),
        Some(Err(status)) if koyo_rpc::detail::of::<pb::Failure>(&status).is_some() => {
            Err(JoinError::Refused(refused(&status)))
        }
        Some(Err(status)) => Err(JoinError::Ended(status)),
        None => Err(JoinError::Ended(Status::unavailable(
            "the host ended the call before the join ended",
        ))),
    }
}

/// The joiner's next step.
async fn asked(
    requests: &mut (impl Stream<Item = Result<pb::JoinRequest, Status>> + Unpin),
) -> Result<Asked, Status> {
    match requests.next().await {
        Some(Ok(request)) => Ok(required(request.step, "the joiner's step")?),
        Some(Err(status)) => Err(status),
        None => Err(Status::cancelled(
            "the joiner ended the call before the join ended",
        )),
    }
}

/// Sends `step` to the joiner.
async fn answer_with(
    responses: &mpsc::Sender<Result<pb::JoinResponse, Status>>,
    step: Answered,
) -> Result<(), Status> {
    let response = pb::JoinResponse { step: Some(step) };
    responses
        .send(Ok(response))
        .await
        .map_err(|_gone| Status::cancelled("the joiner went"))
}
