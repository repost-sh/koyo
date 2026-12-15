//! Requests to update (`docs/remote.md` 5.5, 7.6), whose frames keep their form across wire
//! numbers (`koyo_gateway_control::update`). A host takes one from any member of its pool, a
//! member that speaks another number among them, and has its [`Updater`] carry it out, in this
//! process: restarting the gateway is an update's last act, once the member was told how it
//! ended, and ends the process with it. It takes one at a time. The program that runs the gateway hands the updater in, as it hands in
//! the release, since what an update does depends on the install that program is
//! (`koyo_host`); a gateway given none says it doesn't update itself.
//!
//! A local client asks this gateway to have another host update (`Request::Update`): the gateway
//! makes the request and relays what the host says to it, frame by frame, until the host is done
//! or its gateway restarts.

use std::io;
use std::net::TcpStream;
use std::os::unix::net::UnixStream;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use koyo_gateway_control::framing::{self, Deadline, FrameError};
use koyo_gateway_control::update::{Ask, Asking, Outcome, Proven, Refused, Request, Said, Step};
use koyo_gateway_control::{
    Challenge, DeviceId, Greeting, Label, Side, Signer as _, Transcript, WIRE,
};
use socket2::{SockRef, TcpKeepalive};

use crate::gateway::Gateway;

/// How long a write to the device that asked may make no progress before it counts as gone: the
/// update goes on without it.
const WRITE_WAIT: Duration = Duration::from_secs(10);
/// How long a connection to a host updating may be silent before the system asks whether its far
/// end is still there, and how often after: a host gone mid-update, its machine off or its
/// network lost, ends the relay rather than hold it open.
const KEEPALIVE: Duration = Duration::from_secs(15);
const KEEPALIVE_EVERY: Duration = Duration::from_secs(5);

/// What carries out an update of this host.
pub trait Updater: Send + Sync {
    /// Starts updating this host as `request` asks, on a thread of its own, telling `report` each
    /// step, then how it ended. Restarting this gateway is an update's last act, after that: it
    /// ends this process, and the update's thread with it.
    fn start(&self, request: Request, report: Report);
}

/// Where an update tells how it goes: the connection of the device that asked, for as long as
/// it takes what it's told. It holds the one update this host runs at a time until dropped.
pub struct Report {
    /// `None` once the device stopped taking what it's told.
    stream: Option<TcpStream>,
    _underway: Underway,
}

impl Report {
    /// Tells the device the update took `step`.
    pub fn step(&mut self, step: Step) {
        self.say(&Said::Step(step));
    }

    /// Tells the device how the update ended.
    pub fn end(mut self, outcome: Outcome) {
        log::info!("the update ended: {outcome:?}");
        self.say(&Said::Ended(outcome));
    }

    fn say(&mut self, said: &Said) {
        if let Some(stream) = &self.stream
            && let Err(error) = framing::write(stream, said)
        {
            log::info!("the device that asked to update stopped listening: {error}");
            self.stream = None;
        }
    }
}

/// The one update this host runs, from when it's taken until its report is dropped.
struct Underway(Arc<AtomicBool>);

impl Underway {
    fn take(flag: &Arc<AtomicBool>) -> Option<Underway> {
        flag.compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .ok()
            .map(|_| Underway(Arc::clone(flag)))
    }
}

impl Drop for Underway {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

/// The host's half of a request to update's hello, on `stream`, whose first frame `greeting`
/// opened it and asked as `asking`, within the hello's deadline `wait`: the host proves its key,
/// then takes the caller's proof and what it asks. The request, from a member of the pool; or
/// `None` once the caller was told why not.
pub fn hear(
    gateway: &Gateway,
    stream: &TcpStream,
    wait: &mut Deadline<'_>,
    greeting: &Greeting,
    asking: Asking,
) -> Result<Option<Request>, FrameError> {
    let challenge = Challenge::new()?;
    let transcript = Transcript {
        caller: asking.key,
        caller_address: stream.peer_addr()?,
        host: gateway.device(),
        host_address: stream.local_addr()?,
    };
    framing::write(
        &mut *wait,
        &Proven {
            wire: WIRE,
            release: gateway.config.build.release.clone(),
            key: gateway.device(),
            challenge,
            proof: gateway.key.sign(&transcript.message(
                Label::Update,
                Side::Host,
                &asking.challenge,
            )),
        },
    )?;
    let ask: Ask = framing::read(&mut *wait)?;
    let proven = asking.key.verifies(
        &transcript.message(Label::Update, Side::Caller, &challenge),
        &ask.proof,
    );
    if let Some(refused) = refusal(gateway, asking.key, proven) {
        log::info!(
            "refused {} from {} its request to update: {refused}",
            asking.key,
            transcript.caller_address
        );
        framing::write(&mut *wait, &Said::Refused(refused))?;
        return Ok(None);
    }
    log::info!(
        "{}, on wire {} of Koyo {}, asked this host to update to Koyo {}",
        asking.key,
        greeting.wire,
        greeting.release,
        ask.version
    );
    Ok(Some(ask.request()))
}

/// Why a caller that proved its key, or didn't, may not ask: any member may.
fn refusal(gateway: &Gateway, caller: DeviceId, proven: bool) -> Option<Refused> {
    let pool = gateway.pool();
    if !proven {
        Some(Refused::BadProof)
    } else if pool.is_removed(&caller) {
        Some(Refused::Removed)
    } else if !pool.is_member(&caller) {
        Some(Refused::NotInPool)
    } else {
        None
    }
}

/// Has the updater carry out `request`, telling the device on `stream`: unless the gateway has
/// none, or an update is under way already.
pub fn start(gateway: &Gateway, stream: TcpStream, request: Request) {
    if let Err(error) =
        (stream.set_read_timeout(None)).and(stream.set_write_timeout(Some(WRITE_WAIT)))
    {
        log::info!("the device that asked to update is gone: {error}");
        return;
    }
    let Some(underway) = Underway::take(&gateway.updating) else {
        return said_once(
            &stream,
            Outcome::Failed("Koyo is updating on this host already.".to_owned()),
        );
    };
    let report = Report {
        stream: Some(stream),
        _underway: underway,
    };
    match &gateway.machine.updater {
        Some(updater) => updater.start(request, report),
        None => report.end(Outcome::Failed(
            "Koyo on this host doesn't update itself.".to_owned(),
        )),
    }
}

/// Tells the device on `stream` how its request ended, holding no update.
fn said_once(stream: &TcpStream, outcome: Outcome) {
    if let Err(error) = framing::write(stream, &Said::Ended(outcome)) {
        log::info!("the device that asked to update stopped listening: {error}");
    }
}

/// Has the system ask after the host at the far end of `wire` while it says nothing.
pub fn keep_alive(wire: &TcpStream) -> io::Result<()> {
    let keepalive = TcpKeepalive::new()
        .with_time(KEEPALIVE)
        .with_interval(KEEPALIVE_EVERY);
    SockRef::from(wire).set_tcp_keepalive(&keepalive)
}

/// Passes what the host on `wire` says to the local client on `local`, frame by frame, until the
/// host ends the connection or the client stops taking them.
pub fn relay(host: DeviceId, wire: &TcpStream, local: &UnixStream) {
    loop {
        let said: Said = match framing::read(wire) {
            Ok(said) => said,
            Err(FrameError::Closed) => {
                log::info!("{host} ended its update's connection");
                return;
            }
            Err(error) => {
                log::info!("{host}'s update's connection ended: {error}");
                return;
            }
        };
        if let Said::Ended(outcome) = &said {
            log::info!("{host} updated: {outcome:?}");
        }
        if let Err(error) = framing::write(local, &said) {
            log::info!("the local client following {host}'s update is gone: {error}");
            return;
        }
    }
}

#[cfg(test)]
mod tests;
