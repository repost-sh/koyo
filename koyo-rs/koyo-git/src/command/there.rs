//! A command of Koyo's own in a checkout's container (`docs/cloud.md` 3.3): git, or a folder
//! made, files' kinds, a path's real spelling. It runs plain, its argv as it is, as `koyo`, in
//! its folder, with its environment given through a file in the container, never Incus's request
//! nor its command line ([`Container::run`]), and is waited on: what it reads ends at once,
//! unless it serves a connection.

use std::ffi::OsStr;
use std::io::{Read, Write};

use koyo_place::{Config, Container, Exec, Output, Run};

use super::{Ended, Served, Status, relayed};

/// A command to run in a container: its argv, its folder there, and the environment Koyo gives
/// it.
pub(crate) struct There {
    container: Container,
    argv: Vec<String>,
    cwd: String,
    environment: Config,
}

impl There {
    /// `argv`, to run in `container`'s folder `cwd`, with no environment yet.
    pub(crate) fn new(container: &Container, argv: Vec<String>, cwd: String) -> There {
        There {
            container: container.clone(),
            argv,
            cwd,
            environment: Config::new(),
        }
    }

    /// Sets `key` to `value` in its environment.
    pub(crate) fn env(&mut self, key: &str, value: &OsStr) {
        let value = value.to_string_lossy().into_owned();
        self.environment.insert(key.to_owned(), value);
    }

    pub(crate) fn arg(&mut self, arg: &OsStr) {
        self.argv.push(arg.to_string_lossy().into_owned());
    }

    /// Runs it to its end, what it reads ended at once: how it ended, and what it printed and
    /// said, each read as it comes.
    pub(crate) fn output(&self) -> Result<Ended, String> {
        let Run {
            stdin,
            stdout,
            stderr,
            process,
        } = self.start()?;
        drop(stdin);
        let (stdout, stderr) = std::thread::scope(|scope| {
            let printed = scope.spawn(move || read_whole(stdout));
            let said = scope.spawn(move || read_whole(stderr));
            let joined = |reading: std::thread::ScopedJoinHandle<'_, _>| {
                reading
                    .join()
                    .unwrap_or_else(|panic| std::panic::resume_unwind(panic))
            };
            (joined(printed), joined(said))
        });
        let status = process.wait().map_err(|error| error.to_string())?;
        Ok(Ended {
            status: Status::There(status),
            stdout: stdout?,
            stderr: stderr?,
        })
    }

    /// Runs it as one end of a connection, through its streams ([`relayed`]), to its end.
    pub(super) fn serve(
        &self,
        input: impl Read + Send,
        output: impl Write + Send,
    ) -> Result<Served, String> {
        let Run {
            stdin,
            stdout,
            stderr,
            process,
        } = self.start()?;
        let forwarded = relayed((stdin, stdout, stderr), input, output);
        let status = process.wait().map_err(|error| error.to_string())?;
        Ok((Status::There(status), Ok(forwarded)))
    }

    fn start(&self) -> Result<Run, String> {
        let exec = Exec {
            argv: &self.argv,
            cwd: &self.cwd,
            environment: &self.environment,
        };
        self.container.run(&exec).map_err(|error| error.to_string())
    }
}

/// What `output` gives, to its end.
fn read_whole(mut output: Output) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    match output.read_to_end(&mut bytes) {
        Ok(_) => Ok(bytes),
        Err(error) => Err(format!("its output broke off: {error}")),
    }
}
