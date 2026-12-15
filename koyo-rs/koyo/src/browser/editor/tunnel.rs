//! The app's listener for remote worktrees' workbenches: one port on this Mac's loopback,
//! `127.0.0.1` and `::1` both, where each remote worktree's workbench is its own origin,
//! `http://<worktree>.localhost:<port>/`, which a browser counts as a secure context. Each
//! connection's first request names the worktree in its `Host`; the connection then goes to that
//! worktree's host's workspace service (`ConnectEditor`), its bytes both ways, its head first. A
//! browser keeps a connection to one origin, so every later request on it is the same worktree's.
//! A worktree no route names is `404`, a request with no `Host` `400`, and a head too large `431`.

use std::collections::HashMap;
use std::io::{self, Read as _, Write as _};
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr, TcpListener, TcpStream};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use koyo_workspace_control::{Session, WorktreeId};

use super::server::Failed;
use crate::blocking;

/// The port the listener takes unless the environment names another ([`ENV_PORT`]).
pub const PORT: u16 = 6284;
/// The environment variable that names the port for a Koyo that isn't the released one, as
/// `KOYO_EDITOR_PORT` names the local server's.
pub const ENV_PORT: &str = "KOYO_EDITOR_REMOTE_PORT";
/// The most a first request's head may hold.
const HEAD_MAX: usize = 64 * 1024;
/// How long a first request's head may take to come.
const HEAD_WITHIN: Duration = Duration::from_secs(10);

/// The port the environment asks for, or the released Koyo's.
pub fn port() -> u16 {
    std::env::var(ENV_PORT)
        .ok()
        .and_then(|port| port.parse().ok())
        .unwrap_or(PORT)
}

/// Each remote worktree's route, by the label its origin names it with: its host's session.
type Routes = Arc<Mutex<HashMap<String, (Arc<Session>, WorktreeId)>>>;

/// The listener, which listens until the app quits.
pub struct Tunnel {
    port: u16,
    routes: Routes,
}

impl Tunnel {
    /// Listens on `port` on both loopbacks: another program on it is [`Failed::PortTaken`].
    pub fn listen(port: u16) -> Result<Tunnel, Failed> {
        let four = TcpListener::bind(SocketAddr::from((Ipv4Addr::LOCALHOST, port)))
            .map_err(|_taken| Failed::PortTaken(port))?;
        let six = TcpListener::bind(SocketAddr::from((Ipv6Addr::LOCALHOST, port)));
        let routes = Routes::default();
        for listener in std::iter::once(four).chain(six.ok()) {
            let routes = Arc::clone(&routes);
            blocking::thread("editor-tunnel", move |_| {
                for stream in listener.incoming().flatten() {
                    let routes = Arc::clone(&routes);
                    let carried = blocking::thread("editor-tunnel-connection", move |_| {
                        if let Err(error) = carry(stream, &routes) {
                            log::debug!("an Editor's connection ended: {error}");
                        }
                    });
                    if let Err(error) = carried {
                        log::warn!("couldn't carry an Editor's connection: {error}");
                    }
                }
            })
            .map_err(Failed::from)?;
        }
        Ok(Tunnel { port, routes })
    }

    /// The port it listens on.
    pub fn port(&self) -> u16 {
        self.port
    }

    /// The worktree `worktree`'s connections go to its host's `session` from now on.
    pub fn route(&self, worktree: &WorktreeId, session: Arc<Session>) {
        self.routes.lock().unwrap_or_else(PoisonError::into_inner).insert(worktree.0.clone(), (session, worktree.clone()));
    }

    /// The worktree `worktree`'s connections go nowhere from now on.
    pub fn unroute(&self, worktree: &WorktreeId) {
        self.routes.lock().unwrap_or_else(PoisonError::into_inner).remove(&worktree.0);
    }
}

/// Why a connection isn't carried, as its answer says.
#[derive(Debug, PartialEq, Eq)]
enum Refused {
    NoHost,
    Unknown,
    TooLarge,
}

/// Carries `stream` to the host of the worktree its first request names, or answers why not.
fn carry(mut stream: TcpStream, routes: &Routes) -> io::Result<()> {
    stream.set_read_timeout(Some(HEAD_WITHIN))?;
    let head = match read_head(&mut stream)? {
        Ok(head) => head,
        Err(refused) => return answer(&mut stream, &refused),
    };
    let label = match label_of(&head) {
        Ok(label) => label,
        Err(refused) => return answer(&mut stream, &refused),
    };
    let route = routes.lock().unwrap_or_else(PoisonError::into_inner).get(&label).cloned();
    let Some((session, worktree)) = route else {
        return answer(&mut stream, &Refused::Unknown);
    };
    stream.set_read_timeout(None)?;
    let client = session.client().map_err(io::Error::other)?;
    let (mut incoming, mut outgoing) = client.connect_editor(&worktree).map_err(io::Error::other)?;
    outgoing.write_all(&head)?;
    let mut reading = stream.try_clone()?;
    blocking::thread("editor-tunnel-sent", move |_| {
        let _ = io::copy(&mut reading, &mut outgoing);
    })?;
    let carried = io::copy(&mut incoming, &mut stream);
    let _ = stream.shutdown(std::net::Shutdown::Both);
    carried.map(drop)
}

/// The first request's head, up to its blank line and with any of its body read with it: too
/// large past [`HEAD_MAX`].
fn read_head(stream: &mut TcpStream) -> io::Result<Result<Vec<u8>, Refused>> {
    let mut head = Vec::new();
    let mut piece = [0u8; 4096];
    while !head.windows(4).any(|window| window == b"\r\n\r\n") {
        if head.len() > HEAD_MAX {
            return Ok(Err(Refused::TooLarge));
        }
        let read = stream.read(&mut piece)?;
        if read == 0 {
            return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "the request ended in its head"));
        }
        head.extend_from_slice(&piece[..read]);
    }
    Ok(Ok(head))
}

/// The worktree a request's head names by its `Host`: the label before `.localhost`.
fn label_of(head: &[u8]) -> Result<String, Refused> {
    let text = String::from_utf8_lossy(head);
    let host = (text.split("\r\n").skip(1))
        .take_while(|line| !line.is_empty())
        .find_map(|line| {
            let (name, value) = line.split_once(':')?;
            name.trim().eq_ignore_ascii_case("host").then(|| value.trim().to_owned())
        })
        .ok_or(Refused::NoHost)?;
    let name = host.rsplit_once(':').map_or(host.as_str(), |(name, _)| name);
    let label = name.strip_suffix(".localhost").ok_or(Refused::Unknown)?;
    Ok(label.to_ascii_lowercase())
}

/// Answers `stream` with why it isn't carried, and closes it.
fn answer(stream: &mut TcpStream, refused: &Refused) -> io::Result<()> {
    let status = match refused {
        Refused::NoHost => "400 Bad Request",
        Refused::Unknown => "404 Not Found",
        Refused::TooLarge => "431 Request Header Fields Too Large",
    };
    write!(stream, "HTTP/1.1 {status}\r\nConnection: close\r\nContent-Length: 0\r\n\r\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_request_is_routed_by_the_label_its_host_names_before_localhost() {
        let head = b"GET / HTTP/1.1\r\nhost: 01A27B8E-c4ee.localhost:6284\r\n\r\n";
        assert_eq!(label_of(head), Ok("01a27b8e-c4ee".to_owned()));
        assert_eq!(label_of(b"GET / HTTP/1.1\r\nAccept: */*\r\n\r\n"), Err(Refused::NoHost));
        assert_eq!(label_of(b"GET / HTTP/1.1\r\nHost: example.com\r\n\r\n"), Err(Refused::Unknown));
    }

    #[test]
    fn a_connection_no_route_names_or_with_a_head_too_large_is_answered_and_closed() {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("a port");
        let port = listener.local_addr().expect("its address").port();
        let routes = Routes::default();
        let served = std::thread::spawn(move || {
            for _ in 0..3 {
                let (stream, _) = listener.accept().expect("a connection");
                carry(stream, &routes).expect("answered");
            }
        });
        let ask = |sent: &[u8]| {
            let mut stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).expect("connected");
            let _ = stream.write_all(sent);
            let mut answer = String::new();
            let _ = stream.read_to_string(&mut answer);
            answer
        };
        assert!(ask(b"GET / HTTP/1.1\r\nHost: nowhere.localhost:1\r\n\r\n").starts_with("HTTP/1.1 404"));
        assert!(ask(b"GET / HTTP/1.1\r\n\r\n").starts_with("HTTP/1.1 400"));
        let large = [b"GET / HTTP/1.1\r\nX: ".as_slice(), &vec![b'a'; HEAD_MAX + 10]].concat();
        assert!(ask(&large).starts_with("HTTP/1.1 431"));
        served.join().expect("served");
    }
}
