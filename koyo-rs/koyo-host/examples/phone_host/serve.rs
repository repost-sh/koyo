//! A host for the app's UI tests to join and work (`phone_host serve`), with two projects,
//! `koyo` and `site`, driven over a control line on loopback, a command a connection: the UI
//! tests, running in the Simulator, reach it there as they reach the host's gateway. It prints
//! the line's address first, then runs until its standard input closes, and stops its daemons.
//!
//! - `code`: a new code to join the host with, written as the Mac shows it, for a test to type.
//!
//! Each is answered on a line, `failed: <why>` when it failed, and the connection closed.

use std::io::{self, BufRead as _, BufReader, Read as _, Write as _};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::Path;
use std::time::Duration;

use koyo_host::daemons::Machine;

use crate::host::{Failed, Host};

/// How long a code is good for: a whole run of the app's UI tests.
const CODE_LIFETIME: Duration = Duration::from_mins(30);

/// Runs a host with two projects, its new worktrees in a folder of its own rather than the
/// person's home, answers the control line, and stops it all once standard input closes.
pub fn serve(folder: &Path, program: &Path, agent_host: &Path) -> Result<(), Failed> {
    let programs = (program, agent_host);
    let host = Host::start(folder, "koyo-macbook", programs, Machine::Mac)?;
    host.worktrees_in(&host.root().join("w"))?;
    host.project("koyo")?;
    host.project("site")?;
    let control = TcpListener::bind("127.0.0.1:0")?;
    let address = control.local_addr()?;
    let mut out = io::stdout().lock();
    writeln!(out, "{address}")?;
    out.flush()?;
    drop(out);
    std::thread::Builder::new()
        .name("phone-host-stdin".into())
        .spawn(move || quit_when_stdin_closes(address))?;
    for stream in control.incoming() {
        let stream = stream?;
        let mut line = String::new();
        BufReader::new(&stream).read_line(&mut line)?;
        let answer = match line.trim() {
            "quit" => break,
            "code" => (host.code(CODE_LIFETIME)).map_or_else(
                |error| format!("failed: {error}"),
                |code| code.to_string(),
            ),
            command => format!("failed: no command {command:?}"),
        };
        writeln!(&stream, "{answer}")?;
    }
    drop(host);
    Ok(())
}

/// Tells a running `phone_host serve` listening at `address` to stop and drop its host.
pub fn quit(address: &str) -> Result<(), Failed> {
    let mut stream = TcpStream::connect(address)?;
    stream.set_write_timeout(Some(Duration::from_secs(5)))?;
    stream.write_all(b"quit\n")?;
    stream.flush()?;
    Ok(())
}

/// Waits for standard input to close, then says `quit` on the control line at `address`.
fn quit_when_stdin_closes(address: SocketAddr) {
    let read = io::stdin().lock().read_to_end(&mut Vec::new());
    let quit = read.and_then(|_| TcpStream::connect(address)?.write_all(b"quit\n"));
    if let Err(error) = quit {
        let _ = writeln!(
            io::stderr().lock(),
            "couldn't stop the control line: {error}"
        );
    }
}
