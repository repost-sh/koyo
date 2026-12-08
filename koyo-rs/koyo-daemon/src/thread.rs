//! A daemon's threads, each named, so its log lines and a stack say which it was.

use std::io;

/// Runs `body` on a thread of its own called `name`, which nothing waits for.
///
/// # Errors
/// The system's, when it can't start another thread.
pub fn spawn(name: &str, body: impl FnOnce() + Send + 'static) -> io::Result<()> {
    std::thread::Builder::new()
        .name(name.to_owned())
        .spawn(body)
        .map(drop)
}
