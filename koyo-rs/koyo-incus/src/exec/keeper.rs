//! An exec's own thread: it reads the sockets nobody else reads, answering Incus's pings, until
//! the process has ended, then takes its exit status from the operation while Incus still has it
//! (it forgets an operation five seconds after it ends).

use std::io;
use std::sync::Arc;
use std::thread;

use parking_lot::{Condvar, Mutex};
use serde_json::Value;

use super::socket::Socket;
use crate::{Client, IncusError};

/// How the process ended, once it has.
#[derive(Default)]
pub(crate) struct Outcome {
    status: Mutex<Option<Result<i32, IncusError>>>,
    ended: Condvar,
}

impl Outcome {
    /// Waits for the process's end, and says how it ended.
    pub fn wait(&self) -> Result<i32, IncusError> {
        let mut status = self.status.lock();
        loop {
            if let Some(status) = status.as_ref() {
                return status.clone();
            }
            self.ended.wait(&mut status);
        }
    }

    fn settle(&self, status: Result<i32, IncusError>) {
        *self.status.lock() = Some(status);
        self.ended.notify_all();
    }
}

/// What the thread is given.
pub(crate) struct Kept {
    pub client: Client,
    pub what: String,
    pub operation: String,
    pub control: Arc<Socket>,
    /// The process's input, for a process without a terminal: its writer only writes.
    pub stdin: Option<Arc<Socket>>,
}

/// Starts the exec's thread, which settles the [`Outcome`] it returns.
pub(crate) fn keep(kept: Kept) -> io::Result<Arc<Outcome>> {
    let outcome = Arc::new(Outcome::default());
    let settled = outcome.clone();
    thread::Builder::new()
        .name("incus-exec".to_owned())
        .spawn(move || {
            watch(&kept.control, kept.stdin.as_deref());
            settled.settle(exit_status(&kept.client, &kept.what, &kept.operation));
        })?;
    Ok(outcome)
}

/// Answers Incus's pings on `control` and `stdin` until `control` closes: Incus closes it once
/// the process has ended, and a dropped `Process` shuts it. Each is read before it is waited
/// on, as what arrived with the websocket's handshake was read with it.
fn watch(control: &Socket, stdin: Option<&Socket>) {
    let mut stdin = stdin;
    loop {
        if !control.drain() {
            return;
        }
        if stdin.is_some_and(|socket| !socket.drain()) {
            stdin = None;
        }
        if !sleep(control, stdin) {
            return;
        }
    }
}

/// Sleeps until `control` or `stdin` has something to read, or is closed: whether to go on.
fn sleep(control: &Socket, stdin: Option<&Socket>) -> bool {
    let mut ready = [control.fd(), stdin.map_or(-1, Socket::fd)].map(|fd| libc::pollfd {
        fd,
        events: libc::POLLIN,
        revents: 0,
    });
    loop {
        // SAFETY: two `pollfd`s, of sockets the exec holds open meanwhile; poll skips the
        // second when it is -1.
        if unsafe { libc::poll(ready.as_mut_ptr(), 2, -1) } >= 0 {
            return true;
        }
        if io::Error::last_os_error().kind() != io::ErrorKind::Interrupted {
            return false;
        }
    }
}

/// The process's exit status, from its ended operation: 128 and the signal's number for one a
/// signal killed. Incus fails the operation of a process that exits 126 or 127 ("Command not
/// executable", "Command not found") and still gives its status, which is the process's.
fn exit_status(client: &Client, what: &str, operation: &str) -> Result<i32, IncusError> {
    let ended = client.wait_operation(what, operation)?;
    let status = ended.metadata.get("return").and_then(Value::as_i64);
    match status {
        Some(status) if status >= 0 => i32::try_from(status).map_err(|error| {
            IncusError::answer(what, format!("an exit status of {status}: {error}"))
        }),
        _ if ended.status == "Success" => Err(IncusError::answer(
            what,
            "an exec's end without its exit status",
        )),
        _ => Err(IncusError::incus(what, ended.status_code, ended.err)),
    }
}
