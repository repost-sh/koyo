//! A websocket the stand-in took, an exec's (`exec`) or a listener's of events (`events`): read by
//! one thread, which takes its reader, and written by any through a writer of its own, which
//! sends whole frames.

use std::io::Write as _;
use std::net::Shutdown;
use std::os::unix::net::UnixStream;
use std::sync::Arc;

use parking_lot::Mutex;
use tungstenite::WebSocket;
use tungstenite::handshake::derive_accept_key;
use tungstenite::protocol::Role;
use tungstenite::protocol::frame::Frame;
use tungstenite::protocol::frame::coding::{Data, OpCode};

use super::Request;

pub(super) struct Conn {
    writer: Mutex<UnixStream>,
    reader: Mutex<Option<WebSocket<UnixStream>>>,
}

impl Conn {
    /// Switches `stream` to the websocket `request` asks for, answering its handshake as Incus
    /// does, and pings it, as Incus does once it's joined.
    pub(super) fn accept(request: &Request, mut stream: UnixStream) -> Option<Arc<Conn>> {
        let key = request.header("Sec-WebSocket-Key")?;
        let accepted = derive_accept_key(key.as_bytes());
        let head = format!(
            "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {accepted}\r\n\r\n"
        );
        let reading = (stream.write_all(head.as_bytes()))
            .and_then(|()| stream.try_clone())
            .ok()?;
        let conn = Arc::new(Conn {
            writer: Mutex::new(stream),
            reader: Mutex::new(Some(WebSocket::from_raw_socket(reading, Role::Server, None))),
        });
        conn.ping();
        Some(conn)
    }

    /// A ping, as Incus sends one to keep a websocket.
    pub(super) fn ping(&self) {
        self.send(Frame::ping(b"keepalive".to_vec()));
    }

    fn send(&self, frame: Frame) {
        let mut bytes = Vec::new();
        if frame.format(&mut bytes).is_ok() {
            let _ = self.writer.lock().write_all(&bytes);
        }
    }

    pub(super) fn binary(&self, data: &[u8]) {
        self.send(Frame::message(data.to_vec(), OpCode::Data(Data::Binary), true));
    }

    /// A text message: an event, or, empty, Incus's end of a stream ([`barrier`](Conn::barrier)).
    pub(super) fn text(&self, text: &str) {
        let frame = Frame::message(text.as_bytes().to_vec(), OpCode::Data(Data::Text), true);
        self.send(frame);
    }

    /// Incus's end of a stream: an empty text message.
    pub(super) fn barrier(&self) {
        self.text("");
    }

    pub(super) fn shutdown(&self) {
        let _ = self.writer.lock().shutdown(Shutdown::Both);
    }

    pub(super) fn reader(&self) -> Option<WebSocket<UnixStream>> {
        self.reader.lock().take()
    }
}
