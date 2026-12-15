//! Frames, on the wire and on the local socket alike: `u32 length | CBOR`, the length
//! little-endian. The terminal daemon's frames (`koyo-term-control`'s `framing`) put a kind
//! byte first because some of theirs have binary layouts; every frame here is CBOR, whose
//! enums name their variant, and what the gateway forwards for a service isn't framed at all.

use std::fmt;
use std::io::{self, Read, Write};
use std::net::TcpStream;
use std::time::{Duration, Instant};

use serde::Serialize;
use serde::de::DeserializeOwned;

/// The longest payload a frame may carry: the largest pool goes in it twice over (`pool`), and
/// a caller not yet admitted can't make the gateway hold more.
pub const MAX_FRAME: usize = 1 << 20;

/// The most a read asks for at once: a frame's payload grows by what arrives, never by what
/// its length claims.
const CHUNK: usize = 16 * 1024;

#[derive(Debug)]
pub enum FrameError {
    Io(io::Error),
    /// The other side ended the connection between frames.
    Closed,
    TooLarge(usize),
    /// A payload that isn't what the frame should hold.
    Codec(String),
}

impl FrameError {
    /// Whether reading or writing gave up because nothing went through in time.
    pub fn is_timeout(&self) -> bool {
        matches!(self, FrameError::Io(error)
            if matches!(error.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut))
    }
}

impl fmt::Display for FrameError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            FrameError::Io(error) => write!(f, "{error}"),
            FrameError::Closed => f.write_str("the connection ended"),
            FrameError::TooLarge(len) => {
                write!(f, "a {len}-byte frame is over the {MAX_FRAME}-byte limit")
            }
            FrameError::Codec(detail) => write!(f, "a frame that doesn't read: {detail}"),
        }
    }
}

impl std::error::Error for FrameError {}

impl From<io::Error> for FrameError {
    fn from(error: io::Error) -> Self {
        if error.kind() == io::ErrorKind::UnexpectedEof {
            FrameError::Closed
        } else {
            FrameError::Io(error)
        }
    }
}

/// `value` as one frame, its length first.
pub fn encode<T: Serialize>(value: &T) -> Result<Vec<u8>, FrameError> {
    let mut frame = vec![0u8; 4];
    ciborium::into_writer(value, &mut frame)
        .map_err(|error| FrameError::Codec(error.to_string()))?;
    let len = frame.len() - 4;
    let header = u32::try_from(len)
        .ok()
        .filter(|_| len <= MAX_FRAME)
        .ok_or(FrameError::TooLarge(len))?;
    frame[..4].copy_from_slice(&header.to_le_bytes());
    Ok(frame)
}

/// Writes `value` as one frame, in one write.
pub fn write<T: Serialize>(mut out: impl Write, value: &T) -> Result<(), FrameError> {
    out.write_all(&encode(value)?)?;
    Ok(())
}

/// Reads one frame's payload, undecoded. The payload grows as its bytes arrive.
pub fn read_payload(mut input: impl Read) -> Result<Vec<u8>, FrameError> {
    let mut header = [0u8; 4];
    input.read_exact(&mut header)?;
    let len = u32::from_le_bytes(header) as usize;
    if len > MAX_FRAME {
        return Err(FrameError::TooLarge(len));
    }
    let mut payload = Vec::new();
    let mut chunk = [0u8; CHUNK];
    while payload.len() < len {
        let want = CHUNK.min(len - payload.len());
        match input.read(&mut chunk[..want]) {
            Ok(0) => return Err(FrameError::Closed),
            Ok(read) => payload.extend_from_slice(&chunk[..read]),
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => return Err(error.into()),
        }
    }
    Ok(payload)
}

/// Decodes a payload `read_payload` gave.
pub fn decode<T: DeserializeOwned>(payload: &[u8]) -> Result<T, FrameError> {
    ciborium::from_reader(payload).map_err(|error| FrameError::Codec(error.to_string()))
}

/// Reads one frame and decodes it.
pub fn read<T: DeserializeOwned>(input: impl Read) -> Result<T, FrameError> {
    decode(&read_payload(input)?)
}

/// A connection read and written against one deadline for a whole exchange, however its bytes
/// arrive: each read and write may take what is left of it, and none once it has passed. So a
/// caller that has proven nothing can't hold a hello open by sending it a byte at a time.
pub struct Deadline<'a> {
    stream: &'a TcpStream,
    at: Instant,
}

impl<'a> Deadline<'a> {
    /// `stream`, until `wait` from now.
    pub fn after(stream: &'a TcpStream, wait: Duration) -> Deadline<'a> {
        Deadline {
            stream,
            at: Instant::now() + wait,
        }
    }

    fn left(&self) -> io::Result<Duration> {
        let left = self.at.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "the exchange outlasted its deadline",
            ));
        }
        Ok(left)
    }
}

impl Read for Deadline<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.stream.set_read_timeout(Some(self.left()?))?;
        let mut stream = self.stream;
        stream.read(buf)
    }
}

impl Write for Deadline<'_> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.stream.set_write_timeout(Some(self.left()?))?;
        let mut stream = self.stream;
        stream.write(buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        let mut stream = self.stream;
        stream.flush()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_frame_is_its_length_then_its_cbor() {
        let mut out = Vec::new();
        write(&mut out, &(7u8, "hi")).unwrap();
        assert_eq!(&out[..4], &((out.len() - 4) as u32).to_le_bytes());
        assert_eq!(
            read::<(u8, String)>(&out[..]).unwrap(),
            (7, "hi".to_owned())
        );
    }

    /// Gives `given` and then nothing, remembering the most a read asked it for.
    struct Trickle {
        given: Vec<u8>,
        largest: usize,
    }

    impl Read for Trickle {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            self.largest = self.largest.max(buf.len());
            let len = buf.len().min(self.given.len());
            buf[..len].copy_from_slice(&self.given[..len]);
            self.given.drain(..len);
            Ok(len)
        }
    }

    #[test]
    fn a_payload_grows_as_its_bytes_arrive_not_as_its_length_claims() {
        let mut given = (MAX_FRAME as u32).to_le_bytes().to_vec();
        given.extend_from_slice(b"only this");
        let mut trickle = Trickle { given, largest: 0 };
        assert!(matches!(
            read_payload(&mut trickle),
            Err(FrameError::Closed)
        ));
        assert!(
            trickle.largest <= CHUNK,
            "a claimed {MAX_FRAME} bytes had {} set aside for them",
            trickle.largest
        );
    }

    #[test]
    fn a_deadline_holds_for_the_whole_exchange_however_its_bytes_arrive() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let caller = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let (host, _) = listener.accept().unwrap();
        let drip = std::thread::spawn(move || {
            let mut caller = caller;
            let mut sent = caller.write_all(&1000u32.to_le_bytes()).is_ok();
            while sent {
                std::thread::park_timeout(Duration::from_millis(20));
                sent = caller.write_all(b"x").is_ok();
            }
        });
        let wait = Duration::from_millis(300);
        let started = Instant::now();
        let read = read_payload(Deadline::after(&host, wait));
        let took = started.elapsed();
        drop(host);
        drip.join().unwrap();
        assert!(
            read.as_ref().is_err_and(FrameError::is_timeout),
            "a frame sent a byte at a time outlived its deadline: {read:?}"
        );
        assert!(
            took >= wait && took < wait * 5,
            "the deadline came after {took:?}"
        );
    }

    #[test]
    fn an_oversized_or_cut_frame_is_refused() {
        let mut header = ((MAX_FRAME + 1) as u32).to_le_bytes().to_vec();
        header.extend_from_slice(&[0; 8]);
        assert!(matches!(
            read_payload(&header[..]),
            Err(FrameError::TooLarge(len)) if len == MAX_FRAME + 1
        ));
        let mut out = Vec::new();
        write(&mut out, &"a whole string").unwrap();
        assert!(matches!(
            read::<String>(&out[..out.len() - 1]),
            Err(FrameError::Closed)
        ));
        assert!(matches!(read::<u8>(&out[..]), Err(FrameError::Codec(_))));
    }
}
