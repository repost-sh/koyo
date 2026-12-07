//! The right to block: a file read or written, a path asked of the file system, a process
//! started or waited on. The app's main thread draws the frames and runs the browser engine,
//! so these happen only where a [`Blocking`] is in scope, and one is lent only for one call of
//! a closure: on a thread of its own ([`thread`]), before the first window ([`at_launch`], the
//! crate root's alone), or by what the app builds on [`Blocking::lent`] in its own
//! `blocking.rs`, where it needs GPUI (`spawn`, `on_quit`) or its tests (`in_test`). A function
//! that blocks takes `may: Blocking<'_>`, so its callers need one too. koyo-hygiene holds the
//! shipped build of this crate and the app's to it; `koyo-rs/blocking-debt-host.txt` and
//! `koyo-rs/blocking-debt.txt` list the files that don't keep to it yet.

use std::io;
use std::marker::PhantomData;
use std::time::Instant;

/// Proof that the thread it's lent on may block, for one call of the closure it's lent to: it
/// holds nothing, can't be kept past the call, nor sent to another thread.
#[derive(Clone, Copy)]
pub struct Blocking<'a> {
    call: PhantomData<&'a ()>,
    this_thread: PhantomData<*const ()>,
}

impl Blocking<'_> {
    /// The right to block on this thread, for a crate's own `blocking.rs` alone, to lend for
    /// one call of a closure where blocking is fine: koyo-hygiene fails on a call anywhere else.
    pub fn lent() -> Self {
        Self {
            call: PhantomData,
            this_thread: PhantomData,
        }
    }
}

/// Runs `work` on a thread of its own named `name`, for work that waits on the file system
/// for as long as the app runs.
pub fn thread(name: &str, work: impl FnOnce(Blocking<'_>) + Send + 'static) -> io::Result<()> {
    std::thread::Builder::new()
        .name(name.to_owned())
        .spawn(move || work(Blocking::lent()))
        .map(drop)
}

/// Runs `work`, the reads `what` needs before the first window, on the main thread, and logs
/// how long it held the thread. The crate root's alone.
pub fn at_launch<T>(what: &str, work: impl FnOnce(Blocking<'_>) -> T) -> T {
    let started = Instant::now();
    let made = work(Blocking::lent());
    log::info!(
        "{what} held the main thread {} ms",
        started.elapsed().as_millis()
    );
    made
}
