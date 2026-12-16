//! The service manager's commands, run with a deadline: `launchctl` or `systemctl` that doesn't
//! answer within it is ended and said, never waited on for ever. launchd's `kickstart` of a job
//! whose program it can't spawn doesn't return, and a client that waits on it waits with it.

use std::io;
use std::process::{Child, Command, Stdio};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use super::Ran;

/// How long a command of the service manager may take to answer. Its slowest, a job booted out,
/// returns once launchd has its daemon end.
pub(super) const ANSWERS_WITHIN: Duration = Duration::from_secs(30);

/// How `command`, given nothing on its standard input, ended, once it ends within `deadline`;
/// one that hasn't by then is ended, and that's the error.
pub(super) fn ran(command: &mut Command, deadline: Duration) -> io::Result<Ran> {
    let mut child = (command.stdin(Stdio::null()))
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let out = drained(child.stdout.take());
    let said = drained(child.stderr.take());
    let status = match ended_within(&mut child, deadline) {
        Ok(status) => status,
        Err(error) => {
            let _ = child.kill();
            let _ = child.wait();
            return Err(error);
        }
    };
    Ok(Ran {
        code: status.code(),
        out: joined(out).trim().to_owned(),
        said: joined(said).trim().to_owned(),
    })
}

/// `error`, of running `command`, saying which command it was.
pub(super) fn of(command: &Command, error: &io::Error) -> io::Error {
    let words: Vec<String> = std::iter::once(command.get_program())
        .chain(command.get_args())
        .map(|word| word.display().to_string())
        .collect();
    io::Error::new(error.kind(), format!("{}: {error}", words.join(" ")))
}

/// How `child` ended, polled until `deadline` has gone by.
fn ended_within(child: &mut Child, deadline: Duration) -> io::Result<std::process::ExitStatus> {
    let until = Instant::now() + deadline;
    loop {
        if let Some(status) = child.try_wait()? {
            return Ok(status);
        }
        if Instant::now() >= until {
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                format!("it didn't answer within {} s", deadline.as_secs()),
            ));
        }
        std::thread::park_timeout(Duration::from_millis(20));
    }
}

/// Reads all of `pipe` on a thread of its own, so a command that says a lot never waits on a
/// full pipe while it's waited on.
fn drained(pipe: Option<impl io::Read + Send + 'static>) -> Option<JoinHandle<String>> {
    let mut pipe = pipe?;
    Some(std::thread::spawn(move || {
        let mut bytes = Vec::new();
        let _ = pipe.read_to_end(&mut bytes);
        String::from_utf8_lossy(&bytes).into_owned()
    }))
}

/// What a drained pipe held.
fn joined(drained: Option<JoinHandle<String>>) -> String {
    drained.and_then(|thread| thread.join().ok()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_command_that_answers_is_read_and_one_that_doesnt_is_ended_at_its_deadline() {
        let said = ran(Command::new("/bin/sh").args(["-c", "echo out; echo said >&2; exit 3"]), ANSWERS_WITHIN)
            .unwrap();
        assert_eq!((said.code, said.out.as_str(), said.said.as_str()), (Some(3), "out", "said"));

        let started = Instant::now();
        let error = ran(Command::new("/bin/sleep").arg("30"), Duration::from_millis(200)).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::TimedOut);
        assert!(started.elapsed() < Duration::from_secs(5), "waited {:?}", started.elapsed());
    }
}
