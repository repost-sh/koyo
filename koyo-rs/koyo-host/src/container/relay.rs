//! What passes between `koyo container exec` and its program in the container, until the
//! program ends. Piped, its three standard streams, each its own way: this input to its input,
//! which ends as this one does; its output and error output here, each to its end. With a
//! terminal, this terminal's keys to its terminal, as they're typed, this terminal raw meanwhile
//! as `koyo-term` makes it, and its terminal's screen here; its terminal starts this one's size.
//! Its signals pass from their own thread ([`super::signals`]).

use std::io::{self, Read, Write};
use std::sync::{Arc, mpsc};

use koyo_place::{Container, Exec, Input, Output, Piped, Shell, Size, Terminal};

use super::exec::Failure;
use super::signals::{self, Held, Reached};
use crate::blocking::{self, Blocking};

/// How much is passed at once.
const CHUNK: usize = 16 * 1024;

/// Runs `exec` in `container` in `shell`, piped, and passes its streams and the signals `held`
/// holds until it ends; how it ended.
pub(super) fn piped(
    container: &Container,
    exec: &Exec<'_>,
    shell: Shell,
    held: &Held,
    may: Blocking<'_>,
) -> Result<i32, Failure> {
    let Piped {
        stdin,
        stdout,
        stderr,
        running,
    } = container.start(exec, shell)?;
    let running = Arc::new(running);
    signals::forward(held, Reached::Piped(Arc::clone(&running)))
        .map_err(|error| Failure::Here("its signals", error))?;
    blocking::thread("container-input", move |may| feed(stdin, may))
        .map_err(|error| Failure::Here("its input", error))?;
    let (passed, errors_passed) = mpsc::channel();
    blocking::thread("container-errors", move |may| {
        pass(stderr, io::stderr(), may);
        let _ = passed.send(());
    })
    .map_err(|error| Failure::Here("its error output", error))?;
    pass(stdout, io::stdout(), may);
    let _ = errors_passed.recv();
    Ok(running.wait()?)
}

/// Runs `exec` in `container` in `shell`, in a terminal of its own this terminal's size, and
/// passes this terminal's keys, its screen, and the signals `held` holds until it ends; how it
/// ended. This terminal is raw meanwhile, and as it was after.
pub(super) fn terminal(
    container: &Container,
    exec: &Exec<'_>,
    shell: Shell,
    held: &Held,
    may: Blocking<'_>,
) -> Result<i32, Failure> {
    let size = size().map_err(|error| Failure::Here("its terminal's size", error))?;
    let raw = Raw::enter().map_err(|error| Failure::Here("its terminal", error))?;
    let Terminal {
        input,
        output,
        running,
    } = container.start_terminal(exec, shell, size)?;
    let running = Arc::new(running);
    signals::forward(held, Reached::Terminal(Arc::clone(&running)))
        .map_err(|error| Failure::Here("its signals", error))?;
    blocking::thread("container-keys", move |may| feed(input, may))
        .map_err(|error| Failure::Here("its keys", error))?;
    pass(output, io::stdout(), may);
    let ended = running.wait();
    drop(raw);
    Ok(ended?)
}

/// This terminal's size: the terminal the input is.
pub(super) fn size() -> io::Result<Size> {
    let mut window = libc::winsize {
        ws_row: 0,
        ws_col: 0,
        ws_xpixel: 0,
        ws_ypixel: 0,
    };
    // SAFETY: TIOCGWINSZ fills the winsize given and touches nothing else.
    if unsafe { libc::ioctl(libc::STDIN_FILENO, libc::TIOCGWINSZ, &raw mut window) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(Size {
        width: window.ws_col,
        height: window.ws_row,
    })
}

/// Passes what comes on this input to the program's `input`, until it ends here; the
/// program's ends then, piped.
fn feed(mut input: Input, _: Blocking<'_>) {
    let mut chunk = vec![0; CHUNK];
    let mut stdin = io::stdin().lock();
    loop {
        match stdin.read(&mut chunk) {
            Ok(0) => break,
            Ok(count) => {
                if input.write_all(&chunk[..count]).is_err() {
                    break;
                }
            }
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(_) => break,
        }
    }
    drop(input);
}

/// Passes what the program writes to `output` here to `to`, each part as it comes, until it ends
/// or can't be written.
fn pass(mut output: Output, mut to: impl Write, _: Blocking<'_>) {
    let mut chunk = vec![0; CHUNK];
    loop {
        match output.read(&mut chunk) {
            Ok(0) => break,
            Ok(count) => {
                if to.write_all(&chunk[..count]).and_then(|()| to.flush()).is_err() {
                    break;
                }
            }
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(_) => break,
        }
    }
    drop(output);
}

/// This terminal raw, as it was again when dropped.
struct Raw {
    saved: libc::termios,
}

impl Raw {
    fn enter() -> io::Result<Raw> {
        // SAFETY: a zeroed termios is a valid value for tcgetattr to fill.
        let mut saved: libc::termios = unsafe { std::mem::zeroed() };
        // SAFETY: tcgetattr and tcsetattr read and write the termios given, nothing else.
        unsafe {
            if libc::tcgetattr(libc::STDIN_FILENO, &raw mut saved) != 0 {
                return Err(io::Error::last_os_error());
            }
            let mut raw = saved;
            libc::cfmakeraw(&raw mut raw);
            if libc::tcsetattr(libc::STDIN_FILENO, libc::TCSANOW, &raw const raw) != 0 {
                return Err(io::Error::last_os_error());
            }
        }
        Ok(Raw { saved })
    }
}

impl Drop for Raw {
    fn drop(&mut self) {
        // SAFETY: puts back the termios `enter` read.
        unsafe { libc::tcsetattr(libc::STDIN_FILENO, libc::TCSANOW, &raw const self.saved) };
    }
}
