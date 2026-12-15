//! The Editor's link: the socket Koyo listens on for the companion extension of each
//! workbench (`wire`) while the server runs, one connection a workbench, from the extension
//! host its window runs. A connection is taken only from the server's own Node, as the kernel
//! names the program at its other end, and once its first line is a hello in this build's
//! version of the link; from then on what Koyo tells it is written on a thread of the
//! connection's own, and the thread that read its hello waits for it to close, which the sink
//! hears.

use std::io::{self, BufReader};
use std::net::Shutdown;
use std::os::unix::fs::PermissionsExt as _;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};

use futures::channel::mpsc;
use koyo_frame::lines::{self as frame, FrameError};
use koyo_browser_ipc::mach;

use koyo_daemon::editor::wire::{PROTOCOL, Said, Tell};
use crate::blocking::{self, Blocking};

/// The most bytes a line of the link may be: what a workbench says, and what it's told, is a
/// few paths.
const MAX_LINE: usize = 1 << 20;

/// What comes up the link, and from the server's process.
pub enum Event {
    /// A workbench linked: the folder it has open, and where what Koyo tells it goes.
    Linked {
        link: u64,
        folder: PathBuf,
        tell: Sender<Tell>,
    },
    /// A workbench's link closed: its window reloaded, closed, or its server went.
    Closed { link: u64 },
    /// The server of start `start` ended.
    Exited { start: u64 },
}

/// Where the link's threads put what they hear.
pub type Sink = mpsc::UnboundedSender<Event>;

/// Numbers for links, never reused while the app runs.
static NEXT_LINK: AtomicU64 = AtomicU64::new(1);

/// The link's socket while it's listened on, which is while its server runs.
pub struct Listener {
    socket: PathBuf,
    /// Set once it's closed, for the thread that takes its connections.
    closed: Arc<AtomicBool>,
}

/// Listens at `socket` for the workbenches of the server whose Node is `node`, until the
/// listener is closed: only the person may reach the socket.
pub fn listen(socket: &Path, node: PathBuf, sink: Sink, _: Blocking<'_>) -> io::Result<Listener> {
    let _ = std::fs::remove_file(socket);
    let listener = koyo_daemon::bind(socket)?;
    std::fs::set_permissions(socket, std::fs::Permissions::from_mode(0o600))?;
    let closed = Arc::new(AtomicBool::new(false));
    let closing = closed.clone();
    blocking::thread("editor-link-accept", move |may| {
        for stream in listener.incoming() {
            if closing.load(Ordering::Acquire) {
                return;
            }
            match stream {
                Ok(stream) if from(&stream, &node, may) => serve(stream, &sink, may),
                Ok(_) => log::warn!("a program that isn't the Editor's server tried its link"),
                Err(error) => {
                    log::warn!("the Editor's link stopped listening: {error}");
                    return;
                }
            }
        }
    })?;
    Ok(Listener {
        socket: socket.to_owned(),
        closed,
    })
}

impl Listener {
    /// Stops listening: the thread that takes the connections, woken by one of Koyo's own,
    /// finds the listener closed and ends, and the socket goes. A workbench linked keeps its
    /// connection until its server ends it.
    pub fn close(self, _: Blocking<'_>) {
        self.closed.store(true, Ordering::Release);
        let _ = koyo_daemon::connect(&self.socket);
        let _ = std::fs::remove_file(&self.socket);
    }
}

/// Whether the program at the other end of `stream` is `node`, the server's.
fn from(stream: &UnixStream, node: &Path, _: Blocking<'_>) -> bool {
    mach::Process::at_other_end(stream).is_ok_and(|peer| mach::runs(peer.pid(), node))
}

/// Reads the connection on a thread of its own, which starts the one that writes to it once
/// the workbench has said hello.
fn serve(stream: UnixStream, sink: &Sink, _: Blocking<'_>) {
    let sink = sink.clone();
    let started = blocking::thread("editor-link-read", move |may| read(&stream, &sink, may));
    if let Err(error) = started {
        log::warn!("the Editor's link couldn't be read: {error}");
    }
}

/// A workbench's connection, from its hello to its end.
fn read(stream: &UnixStream, sink: &Sink, may: Blocking<'_>) {
    let mut lines = BufReader::new(stream);
    let Some(Said::Hello { protocol, folder }) = next(&mut lines, may) else {
        log::warn!("a workbench's first line wasn't its hello");
        return;
    };
    if protocol != PROTOCOL {
        log::warn!("a workbench speaks version {protocol} of the link, Koyo {PROTOCOL}");
        return;
    }
    let link = NEXT_LINK.fetch_add(1, Ordering::Relaxed);
    let (tell, told) = channel();
    let writing = stream.try_clone().and_then(|stream| {
        blocking::thread("editor-link-write", move |may| write(stream, &told, may))
    });
    if let Err(error) = writing {
        log::warn!("the Editor's link couldn't be written to: {error}");
        return;
    }
    let folder = PathBuf::from(folder);
    let _ = sink.unbounded_send(Event::Linked { link, folder, tell });
    while next(&mut lines, may).is_some() {}
    let _ = stream.shutdown(Shutdown::Both);
    let _ = sink.unbounded_send(Event::Closed { link });
}

/// The next thing the workbench says: none at the end of its connection, or at a line that
/// is too long or says nothing the link knows, which ends it.
fn next(lines: &mut BufReader<&UnixStream>, _: Blocking<'_>) -> Option<Said> {
    match frame::read_frame(lines, MAX_LINE) {
        Ok(said) => said,
        Err(FrameError::Malformed(error)) => {
            log::warn!("a workbench said what the link doesn't know: {error}");
            None
        }
        Err(FrameError::Io(_) | FrameError::TooLarge(_)) => None,
    }
}

/// Writes what Koyo tells the workbench, until nothing holds its sender or the connection
/// has closed.
fn write(mut stream: UnixStream, told: &Receiver<Tell>, _: Blocking<'_>) {
    for tell in told {
        if frame::write_frame(&mut stream, &tell, MAX_LINE).is_err() {
            break;
        }
    }
    let _ = stream.shutdown(Shutdown::Both);
}

#[cfg(test)]
mod tests {
    use std::io::{Read as _, Write as _};

    use futures::StreamExt as _;

    use super::*;

    /// A connection's two ends, the link's and the workbench's, and what the link hears.
    fn linked() -> (UnixStream, mpsc::UnboundedReceiver<Event>) {
        let (ours, theirs) = UnixStream::pair().expect("a pair of sockets");
        let (sink, heard) = mpsc::unbounded();
        blocking::in_test(|may| serve(ours, &sink, may));
        (theirs, heard)
    }

    fn heard(events: &mut mpsc::UnboundedReceiver<Event>) -> Option<Event> {
        futures::executor::block_on(events.next())
    }

    #[test]
    fn a_workbench_is_linked_by_its_hello_then_told() {
        let (mut workbench, mut events) = linked();
        workbench
            .write_all(b"{\"hello\":{\"protocol\":1,\"folder\":\"/work/app\"}}\n")
            .expect("the hello is written");
        let Some(Event::Linked { link, folder, tell }) = heard(&mut events) else {
            panic!("the workbench isn't linked");
        };
        assert_eq!(folder, Path::new("/work/app"));
        tell.send(Tell::Changes {}).expect("the link takes what it's told");
        let mut told = [0u8; 15];
        workbench.read_exact(&mut told).expect("the workbench is told");
        assert_eq!(&told, b"{\"changes\":{}}\n");
        drop(workbench);
        assert!(matches!(heard(&mut events), Some(Event::Closed { link: of }) if of == link));
    }

    #[test]
    fn a_connection_that_says_no_hello_in_this_version_is_dropped() {
        let (mut workbench, mut events) = linked();
        workbench
            .write_all(b"{\"hello\":{\"protocol\":0,\"folder\":\"/work/app\"}}\n")
            .expect("the hello is written");
        assert!(heard(&mut events).is_none());
    }
}
