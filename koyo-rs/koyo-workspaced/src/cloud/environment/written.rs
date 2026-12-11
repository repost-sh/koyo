//! What an agent has written in a checkout's `.koyo/`, and what it makes of the project
//! (`docs/cloud.md` 4.2 step 4), as the Environment panel shows it: read in the worktree's
//! container by Koyo's own program there (`reader`), one exec, each line it prints all that's
//! known so far: the cheap parts at once, a flake's packages being read, then all of it again
//! once nix has said them ([`Reading`]).

use std::io::{BufRead as _, BufReader, Lines, Read as _};
use std::thread::{self, JoinHandle};

use koyo_place::{Config, Container, Exec, Layout, Output, Process, Run};
use koyo_workspace_control::{Part, Written};

use super::reader::READ;
use crate::cloud::exec::failed;
use crate::config::Own;

/// A read of what's written, as far as it's gone: what's known now, and the reader, while it may
/// say more.
pub struct Reading {
    now: Written,
    rest: Option<Rest>,
}

/// The reader, still running: the lines it has yet to print, what it says on its error output,
/// and its process, which ends with it dropped.
struct Rest {
    lines: Lines<BufReader<Output>>,
    said: JoinHandle<Vec<u8>>,
    process: Process,
}

impl Reading {
    /// What's there while the checkout's container is made: nothing yet, and nothing more.
    pub fn nothing() -> Reading {
        Reading {
            now: Written::default(),
            rest: None,
        }
    }

    /// All that's known now.
    pub fn now(&self) -> &Written {
        &self.now
    }

    /// Reads what the reader says next: whether more is known. A reader that ends with a part
    /// still being read, failing, leaves that part unread, saying why.
    pub fn more(&mut self) -> bool {
        let Some(mut rest) = self.rest.take() else {
            return false;
        };
        match rest.lines.next() {
            Some(Ok(line)) => match serde_json::from_str(&line) {
                Ok(now) => {
                    self.now = now;
                    self.rest = Some(rest);
                    true
                }
                Err(error) => self.unread(&format!("{READ} printed what doesn't read: {error}")),
            },
            Some(Err(error)) => self.unread(&error.to_string()),
            None => match rest.ended() {
                Ok(()) => self.unread(&format!("{READ} ended without saying it")),
                Err(why) => self.unread(&why),
            },
        }
    }

    /// Has the parts still being read unread, as `why` says: whether there were any.
    fn unread(&mut self, why: &str) -> bool {
        let reading = self.now.nix.packages == Part::Reading;
        if reading {
            self.now.nix.packages = Part::Unread { why: why.to_owned() };
        }
        reading
    }
}

impl Rest {
    /// Waits for the reader to end: why it failed, if it did.
    fn ended(self) -> Result<(), String> {
        let status = self.process.wait().map_err(|error| error.to_string())?;
        let said = self.said.join().unwrap_or_default();
        if status == 0 {
            Ok(())
        } else {
            Err(failed(READ, status, &said))
        }
    }
}

/// What the checkout at `checkout` in `container`, laid out as `layout` says, has written in
/// `.koyo/`, and what it makes of the project, read by Koyo's program `own` there: as soon as the
/// reader says it first.
pub fn read(
    container: &Container,
    own: &Own,
    layout: &Layout,
    checkout: &str,
) -> Result<Reading, String> {
    let mut argv = vec![own.program.to_string_lossy().into_owned()];
    argv.extend(own.words.iter().cloned());
    argv.extend([READ.to_owned(), checkout.to_owned(), layout.repository()]);
    let exec = Exec {
        argv: &argv,
        cwd: checkout,
        environment: &Config::new(),
    };
    let Run {
        stdin,
        stdout,
        mut stderr,
        process,
    } = container.run(&exec).map_err(|error| error.to_string())?;
    drop(stdin);
    let said = thread::Builder::new()
        .name("workspace-environment-said".into())
        .spawn(move || {
            let mut said = Vec::new();
            let _ = stderr.read_to_end(&mut said);
            said
        })
        .map_err(|error| format!("Couldn't read what {READ} says: {error}"))?;
    let mut rest = Rest {
        lines: BufReader::new(stdout).lines(),
        said,
        process,
    };
    match rest.lines.next() {
        Some(Ok(line)) => {
            let now = serde_json::from_str(&line)
                .map_err(|error| format!("{READ} printed what doesn't read: {error}"))?;
            Ok(Reading {
                now,
                rest: Some(rest),
            })
        }
        Some(Err(error)) => Err(error.to_string()),
        None => Err(rest.ended().err().unwrap_or_else(|| format!("{READ} said nothing"))),
    }
}
