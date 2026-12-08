//! One of an exec's websockets: a connection Incus holds open for one of the process's streams,
//! or for its control.
//!
//! Its frames are read, and its messages written, under locks of their own, so a read never
//! fails on what a write met: what a peer sent before it stopped reading is still read to its
//! end. Whoever reads answers Incus's pings. The connection's socket doesn't block; a reader or
//! a writer that would wait lets go of its lock and waits on the socket alone (`poll`).

use std::io;
use std::net::Shutdown;
use std::os::fd::{AsRawFd as _, RawFd};
use std::os::unix::net::UnixStream;

use parking_lot::{Mutex, MutexGuard};
use tungstenite::handshake::client::generate_key;
use tungstenite::handshake::derive_accept_key;
use tungstenite::protocol::Role;
use tungstenite::protocol::frame::coding::{Control, Data, OpCode};
use tungstenite::protocol::frame::{Frame, FrameSocket};
use tungstenite::{Bytes, Message, WebSocket};

use crate::http::{self, Response, Upgrade};
use crate::rest::refusal;
use crate::{Client, IncusError};

/// The longest frame read, as long as tungstenite's own limit.
const MAX_FRAME: usize = 16 << 20;

pub(crate) struct Socket {
    reader: Mutex<FrameSocket<UnixStream>>,
    writer: Mutex<WebSocket<UnixStream>>,
    /// The connection's socket, waited on and shut down without either lock.
    stream: UnixStream,
}

/// What arrives on a socket.
pub(crate) enum Incoming {
    Data(Bytes),
    /// The stream's end: Incus's barrier (an empty text message), or the connection closed.
    End,
}

impl Socket {
    /// Joins the operation `operation`'s websocket whose secret is `secret`.
    pub fn connect(
        client: &Client,
        what: &str,
        operation: &str,
        secret: &str,
    ) -> Result<Socket, IncusError> {
        let broken = |error: io::Error| IncusError::connection(what, &error);
        let target = client
            .scoped(&["operations", operation, "websocket"])
            .query("secret", secret);
        let key = generate_key();
        let upgrade = http::upgrade(&client.socket, target.as_str(), &key).map_err(broken)?;
        let (stream, early) = match upgrade {
            Upgrade::Switched {
                stream,
                response,
                early,
            } if switched(&response, &key) => (stream, early),
            Upgrade::Switched { .. } => {
                return Err(IncusError::answer(
                    what,
                    "a websocket handshake that doesn't follow RFC 6455",
                ));
            }
            Upgrade::Refused(response) => return Err(refusal(what, &response)),
        };
        stream.set_nonblocking(true).map_err(broken)?;
        let reader = FrameSocket::from_partially_read(stream.try_clone().map_err(broken)?, early);
        let writing = stream.try_clone().map_err(broken)?;
        let writer = WebSocket::from_raw_socket(writing, Role::Client, None);
        Ok(Socket {
            reader: Mutex::new(reader),
            writer: Mutex::new(writer),
            stream,
        })
    }

    /// The next data that arrives, or the stream's end, waiting for either.
    pub fn next(&self) -> io::Result<Incoming> {
        let mut reader = self.reader.lock();
        loop {
            match reader.read(Some(MAX_FRAME)) {
                Ok(Some(frame)) => {
                    if let Some(incoming) = self.take(frame)? {
                        return Ok(incoming);
                    }
                }
                Ok(None) => return Ok(Incoming::End),
                Err(error) if would_block(&error) => {
                    MutexGuard::unlocked(&mut reader, || self.wait(libc::POLLIN))?;
                }
                Err(error) => return Err(into_io(error)),
            }
        }
    }

    /// Reads what has arrived without waiting, which answers Incus's pings: whether the
    /// connection is still open.
    pub fn drain(&self) -> bool {
        let mut reader = self.reader.lock();
        loop {
            match reader.read(Some(MAX_FRAME)) {
                Ok(Some(frame)) => {
                    let close = frame.header().opcode == OpCode::Control(Control::Close);
                    if close || self.take(frame).is_err() {
                        return false;
                    }
                }
                Ok(None) => return false,
                Err(error) => return would_block(&error),
            }
        }
    }

    /// Sends `message`, waiting until the socket has taken all of it.
    pub fn send(&self, message: Message) -> io::Result<()> {
        let mut writer = self.writer.lock();
        match writer.write(message) {
            Ok(()) => {}
            Err(error) if would_block(&error) => {}
            Err(error) => return Err(into_io(error)),
        }
        loop {
            match writer.flush() {
                Ok(()) => return Ok(()),
                Err(error) if would_block(&error) => {
                    MutexGuard::unlocked(&mut writer, || self.wait(libc::POLLOUT))?;
                }
                Err(error) => return Err(into_io(error)),
            }
        }
    }

    /// Shuts the connection down, `how` it says; one already closed stays so.
    pub fn shutdown(&self, how: Shutdown) {
        let _ = self.stream.shutdown(how);
    }

    pub fn fd(&self) -> RawFd {
        self.stream.as_raw_fd()
    }

    /// What `frame` says to whoever reads: data, the stream's end, or nothing (a ping, which
    /// is answered, or a pong). A stream ends at its first text frame, so a continuation frame
    /// read is always a binary message's.
    fn take(&self, frame: Frame) -> io::Result<Option<Incoming>> {
        match frame.header().opcode {
            OpCode::Data(Data::Binary | Data::Continue) => {
                Ok(Some(Incoming::Data(frame.into_payload())))
            }
            OpCode::Data(Data::Text) | OpCode::Control(Control::Close) => Ok(Some(Incoming::End)),
            OpCode::Control(Control::Ping) => {
                self.pong(frame.into_payload());
                Ok(None)
            }
            OpCode::Control(Control::Pong) => Ok(None),
            OpCode::Data(Data::Reserved(code)) | OpCode::Control(Control::Reserved(code)) => {
                Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!("a websocket frame of the reserved opcode {code:#x}"),
                ))
            }
        }
    }

    /// Answers a ping with `payload`, when the socket takes it now. A connection whose writing
    /// has ended, or whose peer has stopped reading, is still read to its end, as Go's
    /// websockets (Incus's) do with a pong they can't send.
    fn pong(&self, payload: Bytes) {
        let mut writer = self.writer.lock();
        if writer.write(Message::Pong(payload)).is_ok() {
            let _ = writer.flush();
        }
    }

    /// Sleeps until the socket is ready for `events`, or closed.
    fn wait(&self, events: libc::c_short) -> io::Result<()> {
        let mut ready = libc::pollfd {
            fd: self.fd(),
            events,
            revents: 0,
        };
        loop {
            // SAFETY: one `pollfd`, of the socket `self` holds open meanwhile.
            if unsafe { libc::poll(&raw mut ready, 1, -1) } >= 0 {
                return Ok(());
            }
            let error = io::Error::last_os_error();
            if error.kind() != io::ErrorKind::Interrupted {
                return Err(error);
            }
        }
    }
}

/// Whether Incus switched the connection to a websocket as RFC 6455 4.1 asks, its handshake
/// answering the key `key`.
fn switched(response: &Response, key: &str) -> bool {
    let upgrade = response
        .header("Upgrade")
        .is_some_and(|protocol| protocol.eq_ignore_ascii_case("websocket"));
    let connection = response.header("Connection").is_some_and(|options| {
        options
            .split(',')
            .any(|option| option.trim().eq_ignore_ascii_case("upgrade"))
    });
    let accept = derive_accept_key(key.as_bytes());
    let accepted = response.header("Sec-WebSocket-Accept") == Some(accept.as_str());
    upgrade && connection && accepted
}

fn would_block(error: &tungstenite::Error) -> bool {
    matches!(error, tungstenite::Error::Io(error) if error.kind() == io::ErrorKind::WouldBlock)
}

fn into_io(error: tungstenite::Error) -> io::Error {
    match error {
        tungstenite::Error::Io(error) => error,
        other => io::Error::other(other),
    }
}
