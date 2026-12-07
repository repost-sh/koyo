//! The frames of Koyo's links to its three hosts, the browser host, the agent desktop's host
//! and a device's host, and how each link begins: a 4-byte little-endian length, then that many
//! bytes of body, which is each link's own (JSON for the browser host's in `koyo-browser-ipc`,
//! CBOR for the other two in `koyo-desk-wire`). The terminal daemon's frames
//! (`koyo-term-control`) and the app's control socket (`koyo-app-control`) are other
//! formats, and stay their own; the lines the control socket and the workspace service carry
//! are read and written by `lines`. What every client of a daemon speaks over, however it
//! reaches the daemon, is a `Stream`, and the side behind when the two speak different
//! protocols is a `Behind`.

pub mod behind;
pub mod lines;
pub mod stream;

pub use behind::{Behind, Side};
pub use stream::Stream;

use std::error::Error;
use std::fmt;
use std::io::{self, BufReader, Read, Write};
#[cfg(unix)]
use std::os::unix::net::UnixStream;
use std::time::Duration;
#[cfg(unix)]
use std::time::Instant;

/// The largest frame either side sends or takes, so a confused peer can't make the other side
/// allocate without bound: an answer that would be larger is refused.
pub const MAX_FRAME: usize = 16 * 1024 * 1024;

/// How long the other end of a link has to say hello, unless it has more to do first.
pub const HELLO_WITHIN: Duration = Duration::from_secs(10);

/// The largest hello either end takes. A hello is a version, a token and a service name, a few
/// hundred bytes; the largest is the browser host's refusal, whose message can name a path or
/// the places a library was looked for. 64 KiB holds that many times over, and a peer that
/// declares more is refused before anything is allocated for it.
#[cfg(unix)]
const HELLO_MAX: usize = 64 * 1024;

/// Writes the body `encode` puts after the length as one frame, in one write.
///
/// # Errors
/// When `encode` fails, the body is larger than [`MAX_FRAME`] (`InvalidInput`), or the writer
/// fails.
pub fn write<E: Into<Box<dyn Error + Send + Sync>>>(
    writer: &mut impl Write,
    encode: impl FnOnce(&mut Vec<u8>) -> Result<(), E>,
) -> io::Result<()> {
    let mut frame = Vec::with_capacity(64);
    frame.extend_from_slice(&[0; 4]);
    encode(&mut frame).map_err(io::Error::other)?;
    let body = frame.len() - 4;
    if body > MAX_FRAME {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("a message of {body} bytes is larger than a frame"),
        ));
    }
    let len = u32::try_from(body).map_err(io::Error::other)?;
    frame[..4].copy_from_slice(&len.to_le_bytes());
    writer.write_all(&frame)?;
    writer.flush()
}

/// Reads one frame, its body as `decode` makes it. `Ok(None)` is a clean end of the stream
/// between frames. [`frames`] reads a stream of them through a buffer.
///
/// # Errors
/// When the stream ends inside a frame, a frame is larger than [`MAX_FRAME`], or `decode`
/// fails (both `InvalidData`).
pub fn read<T, E: Into<Box<dyn Error + Send + Sync>>>(
    reader: &mut impl Read,
    decode: impl FnOnce(&[u8]) -> Result<T, E>,
) -> io::Result<Option<T>> {
    let Some(frame) = next(reader, MAX_FRAME)? else {
        return Ok(None);
    };
    decode(&frame[4..])
        .map(Some)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))
}

/// The next frame on `reader` whole, its length first, once the length says it is no larger
/// than `limit`. `Ok(None)` is a clean end of the stream between frames.
fn next(reader: &mut impl Read, limit: usize) -> io::Result<Option<Vec<u8>>> {
    let mut len = [0u8; 4];
    match reader.read_exact(&mut len) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => return Ok(None),
        Err(error) => return Err(error),
    }
    let body = u32::from_le_bytes(len) as usize;
    if body > limit {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("a frame of {body} bytes is larger than the link allows"),
        ));
    }
    let mut frame = vec![0u8; 4 + body];
    frame[..4].copy_from_slice(&len);
    reader.read_exact(&mut frame[4..])?;
    Ok(Some(frame))
}

/// The frames on `reader`, each as `read_one` reads it, until the stream ends or fails: what
/// a link's reader thread hears. Read through a buffer, so a frame is one read rather than two.
pub fn frames<R: Read, T>(
    reader: R,
    mut read_one: impl FnMut(&mut BufReader<R>) -> io::Result<Option<T>>,
) -> impl Iterator<Item = T> {
    let mut reader = BufReader::new(reader);
    std::iter::from_fn(move || read_one(&mut reader).ok().flatten())
}

/// Which end of a link this is: each link has the app at one end and a host at the other.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum End {
    App,
    Host,
}

/// The app and its host speak different versions of their link. Each side is named, so what
/// one end says of it the other can show as it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Mismatch {
    pub app: u32,
    pub host: u32,
}

impl fmt::Display for Mismatch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Mismatch { app, host } = self;
        write!(
            f,
            "the app speaks version {app} of its link to the host, and the host version {host}"
        )
    }
}

impl Error for Mismatch {}

/// The other end's hello: the first frame on `stream`, taken off it once all of it comes
/// within `within` and it is no larger than a hello can be, then read by `read_one` as the
/// version the other end speaks and what else it says, and kept if that version is `ours`, the
/// one `us` speaks. Only the hello's own bytes are read off `stream`, unbuffered, so nothing
/// said after it is read before the link's reader has it.
///
/// # Errors
/// When the hello doesn't come whole in time (`TimedOut`) or the stream fails, the first frame
/// is larger than a hello or isn't one (`InvalidData`), or the other end speaks another
/// version: `InvalidData` with a [`Mismatch`] inside.
#[cfg(unix)]
pub fn hello<H>(
    stream: &mut UnixStream,
    within: Duration,
    us: End,
    ours: u32,
    read_one: impl FnOnce(&mut &[u8]) -> io::Result<Option<(u32, H)>>,
) -> io::Result<H> {
    let at = Instant::now() + within;
    let left = || at.saturating_duration_since(Instant::now());
    hello_within(stream, left, us, ours, read_one)
}

/// As [`hello`], with each read given the time `left` says is left, and `left` asked again
/// when a read runs out of it: the time it counts may have stood still meanwhile.
///
/// # Errors
/// As [`hello`].
#[cfg(unix)]
pub fn hello_within<H>(
    stream: &mut UnixStream,
    left: impl FnMut() -> Duration,
    us: End,
    ours: u32,
    read_one: impl FnOnce(&mut &[u8]) -> io::Result<Option<(u32, H)>>,
) -> io::Result<H> {
    let frame = next(&mut Deadline { stream, left }, HELLO_MAX);
    let _ = stream.set_read_timeout(None);
    let heard = match frame? {
        Some(frame) => read_one(&mut frame.as_slice())?,
        None => None,
    };
    let mismatch = |theirs| match us {
        End::App => Mismatch {
            app: ours,
            host: theirs,
        },
        End::Host => Mismatch {
            app: theirs,
            host: ours,
        },
    };
    match heard {
        Some((theirs, hello)) if theirs == ours => Ok(hello),
        Some((theirs, _)) => Err(io::Error::new(io::ErrorKind::InvalidData, mismatch(theirs))),
        None => Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "the other end of the link didn't say hello",
        )),
    }
}

/// `stream`'s reads, each given only the time `left` says is left, so a peer that says its hello
/// a byte at a time can't stretch the wait; a read that runs out of it asks again. A peer that
/// has closed its end can't hold a read up either, and macOS takes no option on a socket shut
/// both ways: its timeout is left as it is, and what the peer said before it went is read.
#[cfg(unix)]
struct Deadline<'a, L> {
    stream: &'a UnixStream,
    left: L,
}

#[cfg(unix)]
impl<L: FnMut() -> Duration> Read for Deadline<'_, L> {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        loop {
            let left = (self.left)();
            if left.is_zero() {
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    "the other end of the link didn't say hello in time",
                ));
            }
            let _ = self.stream.set_read_timeout(Some(left));
            let mut stream = self.stream;
            match stream.read(into) {
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => {}
                read => return read,
            }
        }
    }
}

/// Whether `given` is `token`, in a time that doesn't tell how much of it was right.
#[must_use]
pub fn same_token(given: &str, token: &str) -> bool {
    given.len() == token.len()
        && given
            .bytes()
            .zip(token.bytes())
            .fold(0u8, |acc, (a, b)| acc | (a ^ b))
            == 0
}

#[cfg(test)]
mod tests;
