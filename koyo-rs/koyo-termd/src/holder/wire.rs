//! The holder's protocol (`DESIGN` 4.1, 9.2): frames both ways on its socket, each its kind, its
//! body's length and its body. The holder says hello as a manager connects (its version, its
//! program's pid and the offsets its ring holds), then sends output from an offset the manager
//! asked for and the program's end; a manager attaches from an offset, gives input, a size and
//! signals, and releases a holder whose program's end it took. The hot frames, output and input,
//! carry raw bytes; the rest are a few numbers.

use std::io::{self, Read, Write};

use koyo_term_control::Size;

/// The protocol's version, which a holder says in its hello.
pub const VERSION: u32 = 1;
/// The most a frame's body may hold: more is a stream that isn't the protocol's.
const MOST: usize = 1 << 20;

const HELLO: u8 = 1;
const OUTPUT: u8 = 2;
const EXITED: u8 = 3;
const ATTACH: u8 = 11;
const INPUT: u8 = 12;
const RESIZE: u8 = 13;
const SIGNAL: u8 = 14;
const RELEASE: u8 = 15;

/// What the holder says as a manager connects.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hello {
    pub version: u32,
    /// The program's pid, whose process group signals go to.
    pub pid: u32,
    /// The offsets of the first byte its ring holds and of the byte after its last.
    pub begins: u64,
    pub ends: u64,
}

/// How the program ended: its exit code, or the signal that ended it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ended {
    pub code: Option<i32>,
    pub signal: Option<i32>,
}

/// What a holder sends its manager.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ToManager {
    Hello(Hello),
    /// The program's output from `offset` on.
    Output { offset: u64, bytes: Vec<u8> },
    Exited(Ended),
}

/// Writes the program's output `bytes`, from `offset` on, as one frame: the head and the bytes
/// in one vectored write, the bytes never copied.
pub fn write_output(out: &mut impl Write, offset: u64, bytes: &[u8]) -> io::Result<()> {
    let length = u32::try_from(8 + bytes.len()).map_err(io::Error::other)?;
    let mut head = [0u8; 13];
    head[0] = OUTPUT;
    head[1..5].copy_from_slice(&length.to_be_bytes());
    head[5..].copy_from_slice(&offset.to_be_bytes());
    let mut parts = [io::IoSlice::new(&head), io::IoSlice::new(bytes)];
    let mut parts = &mut parts[..];
    while !parts.is_empty() {
        match out.write_vectored(parts) {
            Ok(0) => return Err(io::ErrorKind::WriteZero.into()),
            Ok(written) => io::IoSlice::advance_slices(&mut parts, written),
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => return Err(error),
        }
    }
    Ok(())
}

/// Makes `stream`'s buffers big enough for a flood's frames: a Unix socket's own are a few
/// kilobytes on macOS, so a frame of output would cross in many steps, each waking the other side.
pub fn widen(stream: &std::os::unix::net::UnixStream) {
    use std::os::fd::AsRawFd as _;
    let size: libc::c_int = 1 << 20;
    for option in [libc::SO_SNDBUF, libc::SO_RCVBUF] {
        // SAFETY: `setsockopt` reads the one integer it's handed, of the length it's told, on a
        // socket `stream` holds open.
        unsafe {
            libc::setsockopt(
                stream.as_raw_fd(),
                libc::SOL_SOCKET,
                option,
                (&raw const size).cast(),
                libc::socklen_t::try_from(size_of::<libc::c_int>()).unwrap_or(4),
            );
        }
    }
}

/// What a manager sends a holder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ToHolder {
    /// Send the output from `from` on, then each byte as it comes; this manager is the holder's
    /// one from now on.
    Attach { from: u64 },
    Input(Vec<u8>),
    Resize(Size),
    Signal(i32),
    /// The program's end was taken: the holder may go.
    Release,
}

impl ToManager {
    pub fn write(&self, out: &mut impl Write) -> io::Result<()> {
        match self {
            ToManager::Hello(hello) => {
                let mut body = Vec::with_capacity(24);
                body.extend_from_slice(&hello.version.to_be_bytes());
                body.extend_from_slice(&hello.pid.to_be_bytes());
                body.extend_from_slice(&hello.begins.to_be_bytes());
                body.extend_from_slice(&hello.ends.to_be_bytes());
                frame(out, HELLO, &[&body])
            }
            ToManager::Output { offset, bytes } => write_output(out, *offset, bytes),
            ToManager::Exited(ended) => frame(out, EXITED, &[&ended_body(*ended)]),
        }
    }

    /// The next frame from `input`; `None` once it ends between frames.
    pub fn read(input: &mut impl Read) -> io::Result<Option<ToManager>> {
        let Some((kind, body)) = read_frame(input)? else {
            return Ok(None);
        };
        let mut body = Body(&body);
        let read = match kind {
            HELLO => ToManager::Hello(Hello {
                version: body.u32()?,
                pid: body.u32()?,
                begins: body.u64()?,
                ends: body.u64()?,
            }),
            OUTPUT => ToManager::Output {
                offset: body.u64()?,
                bytes: body.rest(),
            },
            EXITED => ToManager::Exited(Ended {
                code: body.optional()?,
                signal: body.optional()?,
            }),
            other => return Err(unknown(other)),
        };
        Ok(Some(read))
    }
}

impl ToHolder {
    pub fn write(&self, out: &mut impl Write) -> io::Result<()> {
        match self {
            ToHolder::Attach { from } => frame(out, ATTACH, &[&from.to_be_bytes()]),
            ToHolder::Input(bytes) => frame(out, INPUT, &[bytes]),
            ToHolder::Resize(size) => {
                let cells = [size.cols.to_be_bytes(), size.rows.to_be_bytes()].concat();
                let pixels = [size.cell_width_px.to_be_bytes(), size.cell_height_px.to_be_bytes()];
                frame(out, RESIZE, &[&cells, &pixels.concat()])
            }
            ToHolder::Signal(signal) => frame(out, SIGNAL, &[&signal.to_be_bytes()]),
            ToHolder::Release => frame(out, RELEASE, &[]),
        }
    }

    /// The next frame from `input`; `None` once it ends between frames.
    pub fn read(input: &mut impl Read) -> io::Result<Option<ToHolder>> {
        let Some((kind, body)) = read_frame(input)? else {
            return Ok(None);
        };
        let mut body = Body(&body);
        let read = match kind {
            ATTACH => ToHolder::Attach { from: body.u64()? },
            INPUT => ToHolder::Input(body.rest()),
            RESIZE => ToHolder::Resize(Size {
                cols: body.u16()?,
                rows: body.u16()?,
                cell_width_px: body.u32()?,
                cell_height_px: body.u32()?,
            }),
            SIGNAL => ToHolder::Signal(body.i32()?),
            RELEASE => ToHolder::Release,
            other => return Err(unknown(other)),
        };
        Ok(Some(read))
    }
}

/// `ended`'s body: a code and a signal, each a mark of whether it's there and its value.
fn ended_body(ended: Ended) -> Vec<u8> {
    let mut body = Vec::with_capacity(10);
    for value in [ended.code, ended.signal] {
        body.push(u8::from(value.is_some()));
        body.extend_from_slice(&value.unwrap_or(0).to_be_bytes());
    }
    body
}

/// Writes one frame of `kind` whose body is `parts`, one after the other, in one write.
fn frame(out: &mut impl Write, kind: u8, parts: &[&[u8]]) -> io::Result<()> {
    let length: usize = parts.iter().map(|part| part.len()).sum();
    let length = u32::try_from(length).map_err(io::Error::other)?;
    let mut frame = Vec::with_capacity(5 + length as usize);
    frame.push(kind);
    frame.extend_from_slice(&length.to_be_bytes());
    for part in parts {
        frame.extend_from_slice(part);
    }
    out.write_all(&frame)?;
    out.flush()
}

/// The next frame's kind and body; `None` once `input` ends before a frame begins.
fn read_frame(input: &mut impl Read) -> io::Result<Option<(u8, Vec<u8>)>> {
    let mut head = [0u8; 5];
    let mut read = 0;
    while read < head.len() {
        match input.read(&mut head[read..]) {
            Ok(0) if read == 0 => return Ok(None),
            Ok(0) => return Err(io::ErrorKind::UnexpectedEof.into()),
            Ok(n) => read += n,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => return Err(error),
        }
    }
    let length = u32::from_be_bytes([head[1], head[2], head[3], head[4]]) as usize;
    if length > MOST {
        return Err(invalid(&format!("a frame of {length} bytes")));
    }
    let mut body = vec![0u8; length];
    input.read_exact(&mut body)?;
    Ok(Some((head[0], body)))
}

/// A frame's body, read from its start.
struct Body<'a>(&'a [u8]);

impl Body<'_> {
    fn take<const N: usize>(&mut self) -> io::Result<[u8; N]> {
        let (taken, rest) = (self.0.split_first_chunk::<N>()).ok_or_else(|| invalid("a short frame"))?;
        self.0 = rest;
        Ok(*taken)
    }

    fn u16(&mut self) -> io::Result<u16> {
        Ok(u16::from_be_bytes(self.take()?))
    }

    fn u32(&mut self) -> io::Result<u32> {
        Ok(u32::from_be_bytes(self.take()?))
    }

    fn i32(&mut self) -> io::Result<i32> {
        Ok(i32::from_be_bytes(self.take()?))
    }

    fn u64(&mut self) -> io::Result<u64> {
        Ok(u64::from_be_bytes(self.take()?))
    }

    fn optional(&mut self) -> io::Result<Option<i32>> {
        let [there] = self.take::<1>()?;
        let value = self.i32()?;
        Ok((there == 1).then_some(value))
    }

    fn rest(&mut self) -> Vec<u8> {
        std::mem::take(&mut self.0).to_vec()
    }
}

fn unknown(kind: u8) -> io::Error {
    invalid(&format!("a frame of kind {kind}"))
}

fn invalid(what: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, format!("the holder's protocol has no {what}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_frame_reads_back_as_it_was_written_and_a_stream_ends_between_frames() {
        let to_manager = [
            ToManager::Hello(Hello { version: VERSION, pid: 4242, begins: 7, ends: 1 << 40 }),
            ToManager::Output { offset: 99, bytes: b"\x1b[1mhi\r\n".to_vec() },
            ToManager::Exited(Ended { code: Some(-3), signal: None }),
            ToManager::Exited(Ended { code: None, signal: Some(9) }),
        ];
        let mut stream = Vec::new();
        for frame in &to_manager {
            frame.write(&mut stream).unwrap();
        }
        let mut reading = stream.as_slice();
        for frame in &to_manager {
            assert_eq!(ToManager::read(&mut reading).unwrap().as_ref(), Some(frame));
        }
        assert_eq!(ToManager::read(&mut reading).unwrap(), None);

        let to_holder = [
            ToHolder::Attach { from: 12 },
            ToHolder::Input(vec![0, 255, 3]),
            ToHolder::Resize(Size { cols: 120, rows: 40, cell_width_px: 8, cell_height_px: 20 }),
            ToHolder::Signal(2),
            ToHolder::Release,
        ];
        let mut stream = Vec::new();
        for frame in &to_holder {
            frame.write(&mut stream).unwrap();
        }
        let mut reading = stream.as_slice();
        for frame in &to_holder {
            assert_eq!(ToHolder::read(&mut reading).unwrap().as_ref(), Some(frame));
        }
        assert_eq!(ToHolder::read(&mut reading).unwrap(), None);
    }

    #[test]
    fn a_stream_cut_inside_a_frame_or_of_an_unknown_kind_is_refused() {
        let mut stream = Vec::new();
        ToHolder::Input(b"abc".to_vec()).write(&mut stream).unwrap();
        let cut = &stream[..stream.len() - 1];
        assert_eq!(ToHolder::read(&mut &cut[..]).unwrap_err().kind(), io::ErrorKind::UnexpectedEof);
        let unknown = [99u8, 0, 0, 0, 0];
        assert_eq!(ToHolder::read(&mut &unknown[..]).unwrap_err().kind(), io::ErrorKind::InvalidData);
    }
}
