//! Carrying a fetch's connection on as its bytes come (`docs/hosts.md` H8).

use std::io::{self, Read, Write};

/// The bytes [`relay`] reads at most at a time.
const PIECE: usize = 64 * 1024;

/// Carries what `from` reads to `to` until `from` ends, each read written and flushed before the
/// next. Never [`std::io::copy`], which on Linux splices a socket into a pipe and holds the pipe's
/// lock while it waits on the socket for more, so git, reading that pipe, can't take what already
/// came, and never answers it.
pub fn relay(mut from: impl Read, mut to: impl Write) -> io::Result<()> {
    let mut piece = vec![0u8; PIECE];
    loop {
        match from.read(&mut piece) {
            Ok(0) => return Ok(()),
            Ok(len) => {
                to.write_all(&piece[..len])?;
                to.flush()?;
            }
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => return Err(error),
        }
    }
}
