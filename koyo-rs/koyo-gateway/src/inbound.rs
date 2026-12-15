//! Taking calls (`docs/remote.md` 5.2, 5.3): the listener on the network's place, which drops a
//! caller the network doesn't hear, and the host's half of the hello, after which a control
//! connection runs (`links`), a service connection is forwarded (`forward`), the app's calls are
//! passed on (`proxy`), or a contents connection is served (`contents`). A first frame that asks to update is taken before the wire
//! number is checked (`updating`).
//!
//! A caller in its hello has proven nothing yet, so what it can take is bounded: the whole hello
//! within [`HELLO_WAIT`], however its bytes arrive, at most [`HELLO_CALLERS`] callers in theirs
//! at once, one more dropped as it is taken, and a frame's buffer only as large as what arrived
//! (`framing`). When the system won't give the listener a caller, as when the process is out
//! of descriptors, the listener waits [`STARVED_WAIT`] milliseconds before it asks again, or
//! until it is stopped.

use std::io::{self, Write as _};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::os::fd::AsRawFd;
use std::os::unix::net::UnixStream;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread::JoinHandle;

use koyo_gateway_control::dial::{HELLO_CALLERS, HELLO_WAIT};
use koyo_gateway_control::framing::{self, Deadline, FrameError};
use koyo_gateway_control::update::First;
use koyo_gateway_control::{
    Challenge, DeviceId, Greeting, Hello, HelloBack, Intent, Label, Proof, Refusal, Service, Side,
    Signer as _, Transcript, Verdict, WIRE,
};

use crate::gateway::Gateway;
use crate::{contents, forward, proxy};
use crate::links::{self, Opened};
use crate::updating;

/// How long the listener waits to take callers again when the system gave it none, in
/// milliseconds.
const STARVED_WAIT: libc::c_int = 1000;
/// Waiting with no end.
const FOREVER: libc::c_int = -1;

/// The listeners on one place, served by a thread of their own until stopped.
pub struct Acceptor {
    pub addresses: Vec<SocketAddr>,
    wake: UnixStream,
    thread: JoinHandle<()>,
}

impl Acceptor {
    pub fn start(gateway: &Arc<Gateway>, listeners: Vec<TcpListener>) -> io::Result<Acceptor> {
        let mut addresses = Vec::with_capacity(listeners.len());
        for listener in &listeners {
            listener.set_nonblocking(true)?;
            addresses.push(listener.local_addr()?);
        }
        let (wake, woken) = UnixStream::pair()?;
        let gateway = Arc::clone(gateway);
        let thread = std::thread::Builder::new()
            .name("gateway-accept".into())
            .spawn(move || accept(&gateway, &listeners, &woken))?;
        Ok(Acceptor {
            addresses,
            wake,
            thread,
        })
    }

    /// Stops listening, and returns once the listeners are closed.
    pub fn stop(mut self) {
        let _ = self.wake.write_all(b"x");
        let _ = self.thread.join();
    }
}

/// The callers in their hello: a place among at most [`HELLO_CALLERS`], given up when the
/// hello ends.
struct InHello(Arc<AtomicUsize>);

impl InHello {
    fn take(callers: &Arc<AtomicUsize>) -> Option<InHello> {
        callers
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |now| {
                (now < HELLO_CALLERS).then_some(now + 1)
            })
            .ok()
            .map(|_| InHello(Arc::clone(callers)))
    }
}

impl Drop for InHello {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

fn accept(gateway: &Arc<Gateway>, listeners: &[TcpListener], woken: &UnixStream) {
    let mut fds: Vec<libc::pollfd> = listeners
        .iter()
        .map(AsRawFd::as_raw_fd)
        .chain([woken.as_raw_fd()])
        .map(|fd| libc::pollfd {
            fd,
            events: libc::POLLIN,
            revents: 0,
        })
        .collect();
    let callers = Arc::new(AtomicUsize::new(0));
    loop {
        match wait(&mut fds, FOREVER) {
            Ok(()) => {}
            Err(error) => {
                log::error!("waiting for callers failed: {error}");
                return;
            }
        }
        if fds.last().is_some_and(|woken| woken.revents != 0) {
            return;
        }
        let mut starved = false;
        for (listener, fd) in listeners.iter().zip(&fds) {
            if fd.revents != 0 {
                starved |= !take_callers(gateway, listener, &callers);
            }
        }
        if starved {
            let Some(woken) = fds.last_mut() else {
                return;
            };
            match wait(std::slice::from_mut(woken), STARVED_WAIT) {
                Ok(()) if woken.revents != 0 => return,
                Ok(()) => {}
                Err(error) => {
                    log::error!("waiting to take callers again failed: {error}");
                    return;
                }
            }
        }
    }
}

/// Gives a control connection its `verdict`, kept first as the link to `link`, the peer, if it
/// may be the link, and runs the link if it was kept, with records if the peer keeps them.
fn control(
    gateway: &Arc<Gateway>,
    stream: &TcpStream,
    hello_wait: &mut Deadline<'_>,
    place: InHello,
    link: Option<DeviceId>,
    keeps_records: bool,
    verdict: &Verdict,
) -> Result<(), FrameError> {
    let kept = match link {
        Some(peer) => links::keep(
            gateway,
            Opened {
                peer,
                dialer: peer,
                keeps_records,
                stream: stream.try_clone()?,
            },
        ),
        None => None,
    };
    if let Err(error) = framing::write(hello_wait, verdict) {
        if let Some(kept) = &kept {
            links::abandon(gateway, kept);
        }
        return Err(error);
    }
    drop(place);
    if let Some(kept) = kept {
        links::run(gateway, kept);
    }
    Ok(())
}

/// Waits until one of `fds` is ready, or `timeout` milliseconds pass.
fn wait(fds: &mut [libc::pollfd], timeout: libc::c_int) -> io::Result<()> {
    loop {
        for fd in fds.iter_mut() {
            fd.revents = 0;
        }
        // SAFETY: `poll` reads and writes the entries of the slice given, as many as its
        // length says, whose descriptors stay open while it runs.
        let ready = unsafe { libc::poll(fds.as_mut_ptr(), fds.len() as libc::nfds_t, timeout) };
        if ready >= 0 {
            return Ok(());
        }
        let error = io::Error::last_os_error();
        if error.kind() != io::ErrorKind::Interrupted {
            return Err(error);
        }
    }
}

/// Takes every caller waiting on `listener`; false when the system wouldn't give one, as when
/// the process is out of descriptors.
fn take_callers(
    gateway: &Arc<Gateway>,
    listener: &TcpListener,
    callers: &Arc<AtomicUsize>,
) -> bool {
    loop {
        let (stream, caller) = match listener.accept() {
            Ok(accepted) => accepted,
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => return true,
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::Interrupted | io::ErrorKind::ConnectionAborted
                ) =>
            {
                continue;
            }
            Err(error) => {
                log::warn!("taking a caller failed: {error}; trying again in {STARVED_WAIT} ms");
                return false;
            }
        };
        if !gateway.admits(caller.ip()) {
            log::info!("dropped a caller from {caller}, which isn't on the network");
            continue;
        }
        let Some(place) = InHello::take(callers) else {
            log::debug!("dropped a caller from {caller}: {HELLO_CALLERS} are in their hello");
            continue;
        };
        if let Err(error) = stream.set_nonblocking(false) {
            log::warn!("dropped a caller from {caller}: {error}");
            continue;
        }
        let serving = Arc::clone(gateway);
        if let Err(error) = std::thread::Builder::new()
            .name("gateway-caller".into())
            .spawn(move || serve(&serving, &stream, place))
        {
            log::error!("couldn't start a thread for {caller}: {error}");
        }
    }
}

/// Answers one caller.
fn serve(gateway: &Arc<Gateway>, stream: &TcpStream, place: InHello) {
    let caller = stream.peer_addr();
    if let Err(error) = answer(gateway, stream, place) {
        match caller {
            Ok(caller) => log::debug!("a call from {caller} ended in its hello: {error}"),
            Err(_) => log::debug!("a call ended in its hello: {error}"),
        }
    }
}

/// The host's half of the hello, all of it within [`HELLO_WAIT`], then what the connection is
/// for, its place among the callers in their hello given up. A control connection that may be
/// the link is kept as the link to its peer before the verdict goes out (`links`); one that may
/// not, its caller a member that presented a code, or that isn't kept, a link called by a lower
/// key being up, has its verdict all the same and ends after it.
fn answer(gateway: &Arc<Gateway>, stream: &TcpStream, place: InHello) -> Result<(), FrameError> {
    let mut hello_wait = Deadline::after(stream, HELLO_WAIT);
    let payload = framing::read_payload(&mut hello_wait)?;
    let greeting: Greeting = framing::decode(&payload)?;
    if let Some(asking) = framing::decode::<First>(&payload)?.update {
        let request = updating::hear(gateway, stream, &mut hello_wait, &greeting, asking)?;
        drop(place);
        if let Some(request) = request {
            updating::start(gateway, stream.try_clone()?, request);
        }
        return Ok(());
    }
    if greeting.wire != WIRE {
        log::info!(
            "a caller from {} speaks wire {} of Koyo {}; told it this is wire {WIRE}",
            stream.peer_addr()?,
            greeting.wire,
            greeting.release
        );
        return framing::write(
            &mut hello_wait,
            &Greeting::this(&gateway.config.build.release),
        );
    }
    let hello: Hello = framing::decode(&payload)?;
    let challenge = Challenge::new()?;
    let transcript = Transcript {
        caller: hello.key,
        caller_address: stream.peer_addr()?,
        host: gateway.device(),
        host_address: stream.local_addr()?,
    };
    framing::write(
        &mut hello_wait,
        &HelloBack {
            wire: WIRE,
            release: gateway.config.build.release.clone(),
            key: gateway.device(),
            challenge,
            proof: gateway.key.sign(&transcript.message(
                Label::Hello,
                Side::Host,
                &hello.challenge,
            )),
        },
    )?;
    let proof: Proof = framing::read(&mut hello_wait)?;
    let signed = transcript.message(Label::Hello, Side::Caller, &challenge);
    if !hello.key.verifies(&signed, &proof.proof) {
        log::warn!(
            "{} didn't prove the key {}",
            transcript.caller_address,
            hello.key
        );
        return framing::write(&mut hello_wait, &Verdict::Refused(Refusal::BadProof));
    }
    let verdict = gateway.admit(transcript.caller_address.ip(), &hello, proof.code);
    if let Verdict::Refused(refusal) = &verdict {
        log::info!(
            "refused {} from {}: {refusal}",
            hello.key,
            transcript.caller_address
        );
        return framing::write(&mut hello_wait, &verdict);
    }
    match hello.intent {
        Intent::Control { keeps_records } => {
            let joining_again = proof.code.is_some() && matches!(verdict, Verdict::Admitted(_));
            let link = (!joining_again).then_some(hello.key);
            control(gateway, stream, &mut hello_wait, place, link, keeps_records, &verdict)?;
        }
        Intent::Service(service) => match gateway.open_service(service) {
            Ok(local) => {
                framing::write(&mut hello_wait, &verdict)?;
                drop(place);
                stream.set_read_timeout(None)?;
                stream.set_write_timeout(None)?;
                match service {
                    Service::App => proxy::serve(gateway, hello.key, stream, &local),
                    Service::Terminals | Service::Chats | Service::Workspace => {
                        forward::pipe(gateway, hello.key, stream, &local);
                    }
                }
            }
            Err(refusal) => framing::write(&mut hello_wait, &Verdict::Refused(refusal))?,
        },
        Intent::Contents => {
            framing::write(&mut hello_wait, &verdict)?;
            drop(place);
            contents::serve(gateway, hello.key, stream);
        }
    }
    Ok(())
}
