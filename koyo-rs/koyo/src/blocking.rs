//! The right to block: a file read or written, a path asked of the file system, a process
//! started or waited on. The main thread draws the frames and runs the browser engine, so
//! these happen only where a [`Blocking`] is in scope, and one is lent only for one call of a
//! closure: where the work runs off the main thread ([`spawn`], [`thread`]), as the app quits
//! ([`on_quit`]), or before the first window ([`at_launch`], `main.rs`'s alone). A function
//! that blocks takes `may: Blocking<'_>`, so its callers need one too. `Blocking`, `thread` and
//! `at_launch` are koyo-host's, which a headless host shares (docs/remote.md 7.1); what needs
//! GPUI or the app's tests is built on them here. koyo-hygiene holds the shipped build to it;
//! `koyo-rs/blocking-debt.txt` lists the files that don't keep to it yet. What still holds the
//! main thread, a library's I/O among it, the stall meter logs (`stall`).

use gpui_kit::{App, BackgroundExecutor, Task};
pub use koyo_host::blocking::{Blocking, at_launch, thread};

/// Runs `work` on the background executor, where blocking is fine.
pub fn spawn<T: Send + 'static>(
    executor: &BackgroundExecutor,
    work: impl FnOnce(Blocking<'_>) -> T + Send + 'static,
) -> Task<T> {
    executor.spawn(async move { work(Blocking::lent()) })
}

/// Runs `work` as the app quits, on the main thread, where what's due must land before the
/// process ends.
pub fn on_quit(cx: &mut App, mut work: impl FnMut(Blocking<'_>, &mut App) + 'static) {
    cx.on_app_quit(move |cx| {
        work(Blocking::lent(), cx);
        async {}
    })
    .detach();
}

/// Lends `work` the right to block, in a test or a visual check, where nothing draws.
#[cfg(any(test, feature = "visual-check"))]
pub fn in_test<T>(work: impl FnOnce(Blocking<'_>) -> T) -> T {
    work(Blocking::lent())
}
