//! How a stand-in listens, and how it stops as the test drops it, as Incus's daemon going stops:
//! it takes no more connections, leaves what waits for an operation still running unanswered,
//! and ends every listener of events and every exec's websockets, none joining after, which
//! kills what an exec still runs (137). The threads that read or wait on them end as they do,
//! and it lets go of the folder it took for itself once it no longer listens.

use std::fs::File;
use std::io;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;

use parking_lot::{Condvar, Mutex};

use super::events::Listeners;
use super::exec::Execs;
use super::{Route, Shared, Standin, serve};

impl Standin {
    /// A stand-in listening at `socket`, answering as `route` says, which keeps `held`, the lock
    /// on the folder it took for itself, while it listens.
    pub(super) fn listen(socket: &Path, held: Option<File>, route: Route) -> io::Result<Standin> {
        let listener = UnixListener::bind(socket)?;
        let shared = Arc::new(Shared {
            route,
            requests: Mutex::new(Vec::new()),
            operations: Mutex::default(),
            ended: Condvar::new(),
            events: Mutex::new(Vec::new()),
            happened: Condvar::new(),
            execs: Execs::default(),
            listeners: Listeners::default(),
        });
        let stopping = Arc::new(AtomicBool::new(false));
        let (serving, stop) = (shared.clone(), Arc::clone(&stopping));
        let accepting = thread::Builder::new()
            .name("incus-standin".to_owned())
            .spawn(move || accept(&listener, &serving, &stop))?;
        Ok(Standin {
            socket: socket.to_owned(),
            shared,
            stopping,
            accepting: Some(accepting),
            held,
        })
    }
}

impl Drop for Standin {
    /// Stops listening, waking the thread that takes its connections with one of its own, then
    /// ends what it holds, and lets go of the lock on its folder last.
    fn drop(&mut self) {
        self.stopping.store(true, Ordering::Release);
        let _ = UnixStream::connect(&self.socket);
        if let Some(accepting) = self.accepting.take() {
            let _ = accepting.join();
        }
        self.shared.stop();
        drop(self.held.take());
    }
}

/// Serves each connection `listener` takes, on a thread of its own, until `stopping`.
fn accept(listener: &UnixListener, shared: &Arc<Shared>, stopping: &AtomicBool) {
    for stream in listener.incoming() {
        if stopping.load(Ordering::Acquire) {
            return;
        }
        let Ok(stream) = stream else {
            continue;
        };
        let shared = shared.clone();
        let _ = thread::Builder::new()
            .name("incus-standin-request".to_owned())
            .spawn(move || serve(&shared, stream));
    }
}

impl Shared {
    /// Stops as Incus's daemon going does: what waits for an operation still running is let go
    /// unanswered, and every listener of events and exec's websocket ends, none joining after.
    fn stop(&self) {
        self.operations.lock().stopped = true;
        self.ended.notify_all();
        self.listeners.stop();
        self.execs.stop();
    }
}
