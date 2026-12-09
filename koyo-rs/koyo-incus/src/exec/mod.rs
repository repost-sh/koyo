//! Running a process in an instance (`POST /1.0/instances/{name}/exec`).
//!
//! The request carries no environment: Incus puts a request's environment on the command line
//! of the process it runs the command with (`incusd forkexec … -- env NAME=value … -- cmd …`),
//! which every user of the server can read, so a process is given its environment another way
//! (`koyo_place`'s file, `docs/cloud.md` C9). Incus sets `PATH` and `LANG` itself, and for root
//! `HOME` and `USER`. It starts the process once its websockets are joined: one for each of its
//! standard streams, or one for its terminal, and one for control, which carries its terminal's
//! size and signals. Its streams are a caller's to relay as bytes ([`Input`], [`Output`]); its
//! [`Process`] says how it ended, and when dropped ends it as killing the `incus` client does
//! (F06): Incus kills a process whose control connection closes before it has ended.

mod keeper;
mod socket;

use std::io::{self, Read, Write};
use std::net::Shutdown;
use std::sync::Arc;

use serde::Deserialize;
use serde_json::json;
use tungstenite::{Bytes, Message};

use crate::rest::{decode, json};
use crate::{Client, Config, IncusError};
use keeper::{Kept, Outcome};
use socket::{Incoming, Socket};

/// A program to run in an instance, and how.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Command {
    /// The program and its arguments; the program is looked for in Incus's `PATH`.
    pub argv: Vec<String>,
    /// Its user and group ids, in the instance; it has no other groups.
    pub user: u32,
    pub group: u32,
    /// Its working folder, in the instance.
    pub cwd: String,
}

/// A terminal's size, in cells.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Size {
    pub width: u16,
    pub height: u16,
}

/// A process with its standard streams, apart.
pub struct Piped {
    pub stdin: Input,
    pub stdout: Output,
    pub stderr: Output,
    pub process: Process,
}

/// A process in a terminal of its own: one stream each way, and the window it sees.
pub struct Terminal {
    pub input: Input,
    pub output: Output,
    pub window: Window,
    pub process: Process,
}

/// What a process reads: its standard input, or its terminal's keys. Each write is sent whole
/// before it returns.
pub struct Input {
    socket: Arc<Socket>,
    /// Whether dropping it ends the stream: a process's standard input ends, as a pipe closed;
    /// a terminal's stays open for as long as the process runs.
    ends: bool,
}

/// What a process writes: its standard output or error, or its terminal's screen, to its end.
/// Incus finishes an exec once its output has been read to its end or let go. Its end, or
/// dropping it, closes its connection: a terminal's input's too.
pub struct Output {
    socket: Arc<Socket>,
    held: Bytes,
    ended: bool,
}

/// A terminal's window.
pub struct Window {
    what: String,
    control: Arc<Socket>,
}

/// The process exec started. Dropping it ends the process, unless it has ended.
pub struct Process {
    what: String,
    control: Arc<Socket>,
    outcome: Arc<Outcome>,
}

#[derive(Deserialize)]
struct Started {
    id: String,
    metadata: Secrets,
}

#[derive(Deserialize)]
struct Secrets {
    fds: Config,
}

impl Client {
    /// Starts `command` in the instance `instance`, its standard streams apart.
    pub fn exec(&self, instance: &str, command: &Command) -> Result<Piped, IncusError> {
        let what = exec_what(instance, command);
        let started = self.start(&what, instance, command, None)?;
        let control = Arc::new(self.join(&what, &started, "control")?);
        let stdin = Arc::new(self.join(&what, &started, "0")?);
        let stdout = self.join(&what, &started, "1")?;
        let stderr = self.join(&what, &started, "2")?;
        let process = self.keep(what, started.id, control, Some(stdin.clone()))?;
        Ok(Piped {
            stdin: Input { socket: stdin, ends: true },
            stdout: Output::new(stdout),
            stderr: Output::new(stderr),
            process,
        })
    }

    /// Starts `command` in the instance `instance`, in a terminal of its own of `size`.
    pub fn exec_terminal(
        &self,
        instance: &str,
        command: &Command,
        size: Size,
    ) -> Result<Terminal, IncusError> {
        let what = exec_what(instance, command);
        let started = self.start(&what, instance, command, Some(size))?;
        let control = Arc::new(self.join(&what, &started, "control")?);
        let terminal = Arc::new(self.join(&what, &started, "0")?);
        let window = Window {
            what: what.clone(),
            control: control.clone(),
        };
        let process = self.keep(what, started.id, control, None)?;
        Ok(Terminal {
            input: Input {
                socket: terminal.clone(),
                ends: false,
            },
            output: Output::new_shared(terminal),
            window,
            process,
        })
    }

    fn start(
        &self,
        what: &str,
        instance: &str,
        command: &Command,
        terminal: Option<Size>,
    ) -> Result<Started, IncusError> {
        let size = terminal.unwrap_or(Size {
            width: 0,
            height: 0,
        });
        let body = json!({
            "command": command.argv,
            "user": command.user,
            "group": command.group,
            "cwd": command.cwd,
            "interactive": terminal.is_some(),
            "width": size.width,
            "height": size.height,
            "wait-for-websocket": true,
            "record-output": false,
        });
        let target = self.scoped(&["instances", instance, "exec"]);
        let answer = self.request(what, "POST", &target, Vec::new(), json(&body))?;
        if answer.operation.is_none() {
            return Err(IncusError::answer(what, "an exec without its operation"));
        }
        decode(what, answer.metadata)
    }

    /// Joins the started exec's websocket for `fd`.
    fn join(&self, what: &str, started: &Started, fd: &str) -> Result<Socket, IncusError> {
        let Some(secret) = started.metadata.fds.get(fd) else {
            return Err(IncusError::answer(what, format!("an exec without a websocket {fd}")));
        };
        Socket::connect(self, what, &started.id, secret)
    }

    fn keep(
        &self,
        what: String,
        operation: String,
        control: Arc<Socket>,
        stdin: Option<Arc<Socket>>,
    ) -> Result<Process, IncusError> {
        let kept = Kept {
            client: self.clone(),
            what: what.clone(),
            operation,
            control: control.clone(),
            stdin,
        };
        let outcome = keeper::keep(kept).map_err(|error| IncusError::connection(&what, &error))?;
        Ok(Process {
            what,
            control,
            outcome,
        })
    }
}

fn exec_what(instance: &str, command: &Command) -> String {
    let program = command.argv.first().map_or("", String::as_str);
    format!("exec {program} in instance {instance}")
}

impl Process {
    /// Sends the process exec started the signal numbered `signal` on the server (Linux's:
    /// `SIGTERM` is 15). It reaches that process alone, not those it started (F06).
    pub fn signal(&self, signal: i32) -> Result<(), IncusError> {
        let message = json!({ "command": "signal", "signal": signal });
        self.control
            .send(Message::text(message.to_string()))
            .map_err(|error| IncusError::connection(&format!("signal {}", self.what), &error))
    }

    /// Waits for the process to end and its output to be read, and says how it ended: its exit
    /// status, 128 and the signal's number for one a signal killed. Fails, with Incus's message,
    /// for a process Incus couldn't start.
    pub fn wait(&self) -> Result<i32, IncusError> {
        self.outcome.wait()
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        self.control.shutdown(Shutdown::Both);
    }
}

impl Window {
    /// Gives the terminal `size`, which the program in it is told of.
    pub fn resize(&self, size: Size) -> Result<(), IncusError> {
        let message = json!({
            "command": "window-resize",
            "args": { "width": size.width.to_string(), "height": size.height.to_string() },
        });
        self.control
            .send(Message::text(message.to_string()))
            .map_err(|error| IncusError::connection(&format!("resize {}", self.what), &error))
    }
}

impl Write for Input {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if bytes.is_empty() {
            return Ok(0);
        }
        self.socket
            .send(Message::Binary(Bytes::copy_from_slice(bytes)))?;
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Drop for Input {
    fn drop(&mut self) {
        if self.ends {
            self.socket.shutdown(Shutdown::Write);
        }
    }
}

impl Output {
    fn new(socket: Socket) -> Output {
        Output::new_shared(Arc::new(socket))
    }

    fn new_shared(socket: Arc<Socket>) -> Output {
        Output {
            socket,
            held: Bytes::new(),
            ended: false,
        }
    }
}

impl Drop for Output {
    fn drop(&mut self) {
        self.socket.shutdown(Shutdown::Both);
    }
}

impl Read for Output {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        if buffer.is_empty() {
            return Ok(0);
        }
        while self.held.is_empty() {
            if self.ended {
                return Ok(0);
            }
            match self.socket.next()? {
                Incoming::Data(data) => self.held = data,
                Incoming::End => {
                    self.ended = true;
                    self.socket.shutdown(Shutdown::Both);
                }
            }
        }
        let count = buffer.len().min(self.held.len());
        buffer[..count].copy_from_slice(&self.held.split_to(count));
        Ok(count)
    }
}
