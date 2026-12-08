//! HTTP/1.1 on Incus's unix socket: one connection per request, closed once it's answered.
//!
//! Incus's server is Go's, which answers a body of unknown length in chunks and takes one in
//! chunks too, so a body read from a stream goes out chunked.

use std::io::{self, BufReader, BufWriter, Read, Write as _};
use std::os::unix::net::UnixStream;
use std::path::Path;

/// The longest head an answer may have: Incus's are a few hundred bytes.
const MAX_HEAD: usize = 64 * 1024;

/// How much of a streamed body goes in one chunk.
const CHUNK: usize = 64 * 1024;

/// What a request carries.
pub(crate) enum Body<'a> {
    Empty,
    /// JSON, its length known.
    Json(Vec<u8>),
    /// Bytes, their length known.
    Bytes(&'a [u8]),
    /// Bytes read to the stream's end, sent in chunks.
    Stream(&'a mut dyn Read),
}

pub(crate) struct Request<'t, 'b> {
    pub method: &'static str,
    /// The path and query.
    pub target: &'t str,
    pub headers: Vec<(&'static str, String)>,
    pub body: Body<'b>,
}

pub(crate) struct Response {
    pub status: u16,
    /// Names as received.
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Response {
    /// The first header called `name`, whatever its case.
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }
}

/// Sends `request` on a connection of its own to `socket`, and reads the whole answer.
pub(crate) fn send(socket: &Path, request: Request<'_, '_>) -> io::Result<Response> {
    let stream = UnixStream::connect(socket)?;
    write_request(&stream, request)?;
    let mut reader = BufReader::new(&stream);
    let mut response = read_head(&mut reader)?;
    response.body = read_body(&mut reader, &response)?;
    Ok(response)
}

/// A websocket asked for: the connection once Incus has switched it to the websocket's
/// protocol, or Incus's answer when it hasn't.
pub(crate) enum Upgrade {
    Switched {
        stream: UnixStream,
        /// Incus's answer, its head alone.
        response: Response,
        /// What arrived after the answer, the websocket's first bytes.
        early: Vec<u8>,
    },
    Refused(Response),
}

/// Asks for the websocket at `target`, its handshake's key `key` (RFC 6455 4.1).
pub(crate) fn upgrade(socket: &Path, target: &str, key: &str) -> io::Result<Upgrade> {
    let stream = UnixStream::connect(socket)?;
    let request = format!(
        "GET {target} HTTP/1.1\r\nHost: incus\r\nUser-Agent: koyo\r\n\
         Connection: Upgrade\r\nUpgrade: websocket\r\n\
         Sec-WebSocket-Version: 13\r\nSec-WebSocket-Key: {key}\r\n\r\n"
    );
    (&stream).write_all(request.as_bytes())?;
    let mut reader = BufReader::new(&stream);
    let mut response = read_head(&mut reader)?;
    if response.status != 101 {
        response.body = read_body(&mut reader, &response)?;
        return Ok(Upgrade::Refused(response));
    }
    let early = reader.buffer().to_vec();
    drop(reader);
    Ok(Upgrade::Switched {
        stream,
        response,
        early,
    })
}

fn write_request(stream: &UnixStream, request: Request<'_, '_>) -> io::Result<()> {
    let mut out = BufWriter::new(stream);
    write!(
        out,
        "{} {} HTTP/1.1\r\nHost: incus\r\nUser-Agent: koyo\r\nConnection: close\r\n",
        request.method, request.target
    )?;
    for (name, value) in &request.headers {
        write!(out, "{name}: {value}\r\n")?;
    }
    match request.body {
        Body::Empty => out.write_all(b"\r\n")?,
        Body::Json(json) => {
            write!(out, "Content-Type: application/json\r\n")?;
            write!(out, "Content-Length: {}\r\n\r\n", json.len())?;
            out.write_all(&json)?;
        }
        Body::Bytes(bytes) => {
            write!(out, "Content-Type: application/octet-stream\r\n")?;
            write!(out, "Content-Length: {}\r\n\r\n", bytes.len())?;
            out.write_all(bytes)?;
        }
        Body::Stream(reader) => {
            write!(out, "Content-Type: application/octet-stream\r\n")?;
            write!(out, "Transfer-Encoding: chunked\r\n\r\n")?;
            let mut chunk = vec![0; CHUNK];
            loop {
                let read = match reader.read(&mut chunk) {
                    Ok(0) => break,
                    Ok(read) => read,
                    Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                    Err(error) => return Err(error),
                };
                write!(out, "{read:x}\r\n")?;
                out.write_all(&chunk[..read])?;
                out.write_all(b"\r\n")?;
            }
            out.write_all(b"0\r\n\r\n")?;
        }
    }
    out.flush()
}

/// The status line and headers, read to the empty line that ends them.
fn read_head(reader: &mut impl io::BufRead) -> io::Result<Response> {
    let mut head = Vec::new();
    while !head.ends_with(b"\r\n\r\n") {
        if reader.read_until(b'\n', &mut head)? == 0 {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "Incus closed the connection before answering",
            ));
        }
        if head.len() > MAX_HEAD {
            return Err(invalid("an answer's head over 64 KiB"));
        }
    }
    let mut fields = [httparse::EMPTY_HEADER; 64];
    let mut parsed = httparse::Response::new(&mut fields);
    match parsed.parse(&head) {
        Ok(httparse::Status::Complete(_)) => {}
        Ok(httparse::Status::Partial) => return Err(invalid("an answer's head cut short")),
        Err(error) => return Err(invalid(format!("an answer's head that isn't HTTP: {error}"))),
    }
    let headers = parsed
        .headers
        .iter()
        .map(|field| {
            let value = String::from_utf8_lossy(field.value).into_owned();
            (field.name.to_owned(), value)
        })
        .collect();
    Ok(Response {
        status: parsed.code.unwrap_or_default(),
        headers,
        body: Vec::new(),
    })
}

/// The body that follows `head`: in chunks, of its length, or to the connection's end.
fn read_body(reader: &mut impl io::BufRead, head: &Response) -> io::Result<Vec<u8>> {
    let chunked = head
        .header("Transfer-Encoding")
        .is_some_and(|coding| coding.eq_ignore_ascii_case("chunked"));
    let mut body = Vec::new();
    if chunked {
        body = read_chunked(reader)?;
    } else if let Some(length) = head.header("Content-Length") {
        let length: usize = length
            .trim()
            .parse()
            .map_err(|error| invalid(format!("a Content-Length of {length:?}: {error}")))?;
        body = vec![0; length];
        reader.read_exact(&mut body)?;
    } else {
        reader.read_to_end(&mut body)?;
    }
    Ok(body)
}

/// A body sent in chunks: each a length in hex on a line of its own, then that many bytes, to
/// one of length 0 and the trailer's lines.
fn read_chunked(reader: &mut impl io::BufRead) -> io::Result<Vec<u8>> {
    let mut body = Vec::new();
    let mut line = String::new();
    loop {
        line.clear();
        reader.read_line(&mut line)?;
        let size = line.split(';').next().unwrap_or_default().trim();
        let size = usize::from_str_radix(size, 16)
            .map_err(|error| invalid(format!("a chunk's size of {size:?}: {error}")))?;
        if size == 0 {
            break;
        }
        let start = body.len();
        body.resize(start + size, 0);
        reader.read_exact(&mut body[start..])?;
        line.clear();
        reader.read_line(&mut line)?;
    }
    loop {
        line.clear();
        if reader.read_line(&mut line)? == 0 || line.trim_end().is_empty() {
            return Ok(body);
        }
    }
}

fn invalid(what: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, what.into())
}
