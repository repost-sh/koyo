//! The runtime gRPC runs on in a process of threads: started the first time it's asked for and
//! kept for the process's life, its two workers named `koyo-rpc`. A thread of the process waits
//! on it with `block_on`, where it may block; a task of another runtime awaits what it spawns.

use std::io;
use std::sync::{Mutex, OnceLock, PoisonError};

use tokio::runtime::{Builder, Runtime};

/// Its workers: a daemon's calls are short, and their work goes to the daemon's own threads.
const WORKERS: usize = 2;

static RUNTIME: OnceLock<Runtime> = OnceLock::new();
/// Held while the runtime is started, so it is started once: a runtime made and let go would
/// stop where its dropping may not block.
static STARTING: Mutex<()> = Mutex::new(());

/// The process's gRPC runtime, started now when it isn't yet.
pub fn runtime() -> io::Result<&'static Runtime> {
    if let Some(runtime) = RUNTIME.get() {
        return Ok(runtime);
    }
    let _starting = STARTING.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(runtime) = RUNTIME.get() {
        return Ok(runtime);
    }
    let built = Builder::new_multi_thread()
        .worker_threads(WORKERS)
        .thread_name("koyo-rpc")
        .enable_all()
        .build()?;
    Ok(RUNTIME.get_or_init(|| built))
}
