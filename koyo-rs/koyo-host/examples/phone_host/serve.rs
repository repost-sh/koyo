//! A host for the app's UI tests to join and work (`phone_host serve`), a Mac whose app lays out
//! its `koyo` project's main checkout in two tabs (`mac`), driven over a control line on
//! loopback, a command a connection: the UI tests, running in the Simulator, reach it there as
//! they reach the host's gateway. It prints the line's address first, then runs until its
//! standard input closes, and stops its daemons.
//!
//! - `code`: a new code to join the host with, written as the Mac shows it, for a test to type.
//! - `stop`: stops the host's gateway, so its devices can't reach it, answering `stopping`
//!   first: the connections end as it stops, which may take longer than devices take to call
//!   again, and a test watches what a device shows meanwhile. The next command waits for it.
//! - `start`: starts the gateway again on the port it had.
//! - `replace`: sets the host up again, as switching remote access off and on does: its gateway
//!   wiped and started again on the port it had, under a new key, a pool of one; answered
//!   `replaced` once it listens. The devices that joined it before know it no more.
//! - `join <name>`: a phone of the core's own, called `name`, joins the pool, as another of the
//!   person's devices does.
//! - `remove <name>`: the device called `name` is removed from the pool by the host, as
//!   `koyo remote remove` does.
//! - `make-chat [project]`, `open-terminal [project]`: the phone that joined last makes a chat or
//!   opens a terminal in the host's project `project`, `koyo` unless named, as another of the
//!   person's devices would, answering its id. The host has two projects, `koyo` and `site`.
//! - `close-terminal <handle>`, `close-chat <thread>`: the phone that joined last closes the
//!   terminal or the chat on every device.
//! - `say-chat <thread> <text>`: the phone that joined last says `text` in the chat, which its
//!   agent answers, answering `said` once the host has it.
//! - `mac-split`: the Mac splits the first pane of its first tab, a terminal below it, as the
//!   person at the Mac does; answered `split`.
//! - `mac-tab <handle>`: the Mac shows the terminal `handle` in a tab of its own, its first, as
//!   the person at the Mac opens a terminal another device made; answered `shown`.
//! - `mac-heard <operation>`: what the Mac's app was asked last of `operation` (`pane_split`,
//!   `pane_close`, `tab_reopen`, `tab_move`), within a few seconds, as JSON, and by whom.
//!
//! Each is answered on a line, `failed: <why>` when it failed, and the connection closed.

use std::collections::BTreeMap;
use std::io::{self, BufRead as _, BufReader, Read as _, Write as _};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::time::Duration;

use koyo_agent::ids::ThreadId;
use koyo_host::daemons::Machine;
use koyo_phone::{Act, Answer, Config, Phone, Request};
use koyo_term_control::Handle;

use crate::host::{Failed, Host};
use crate::mac::MacApp;

/// How long a code is good for: a whole run of the app's UI tests.
const CODE_LIFETIME: Duration = Duration::from_mins(30);
/// How long `mac-heard` waits for the Mac to be asked what it names.
const HEARD_WITHIN: Duration = Duration::from_secs(5);

/// What the control line keeps between commands.
struct Served {
    host: Host,
    /// The port the gateway listened on first, which it starts on again.
    port: u16,
    /// The phones that joined on a `join`, kept until the host stops.
    joined: Vec<Phone>,
    /// The projects the host has, by name, where another device makes a chat or a terminal.
    projects: BTreeMap<String, PathBuf>,
    /// The Mac's app, which lays the `koyo` project's main checkout out.
    mac: MacApp,
}

/// Runs a host with two projects, its new worktrees in a folder of its own rather than the
/// person's home, answers the control line, and stops it all once standard input closes.
pub fn serve(folder: &Path, program: &Path, agent_host: &Path) -> Result<(), Failed> {
    let programs = (program, agent_host);
    let host = Host::start(folder, "koyo-macbook", programs, Machine::Mac)?;
    host.worktrees_in(&host.root().join("w"))?;
    let koyo = host.project("koyo")?;
    let site = host.project("site")?;
    let port = host.port()?;
    let mac = MacApp::start(&host.data(), &koyo)?;
    let projects = BTreeMap::from([("koyo".to_owned(), koyo), ("site".to_owned(), site)]);
    let mut served = Served {
        host,
        port,
        joined: Vec::new(),
        projects,
        mac,
    };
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
        let command = line.trim();
        if command == "quit" {
            break;
        }
        if command == "stop" {
            writeln!(&stream, "stopping")?;
            drop(stream);
            if let Err(error) = served.host.stop_gateway() {
                let _ = writeln!(io::stderr().lock(), "couldn't stop the gateway: {error}");
            }
            continue;
        }
        let answer = served
            .answer(command)
            .unwrap_or_else(|error| format!("failed: {error}"));
        writeln!(&stream, "{answer}")?;
    }
    drop(served.joined);
    drop(served.host);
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

impl Served {
    fn answer(&mut self, command: &str) -> Result<String, Failed> {
        match command.split_once(' ') {
            None if command == "code" => {
                (self.host.code(CODE_LIFETIME)).map(|code| code.to_string())
            }
            None if command == "start" => {
                (self.host.start_gateway(self.port)).map(|()| "started".to_owned())
            }
            None if command == "replace" => {
                (self.host.set_up_again(self.port)).map(|()| "replaced".to_owned())
            }
            Some(("join", name)) => self.join(name).map(|()| "joined".to_owned()),
            Some(("remove", name)) => self.remove(name).map(|()| "removed".to_owned()),
            None if command == "make-chat" => self.answer("make-chat koyo"),
            Some(("make-chat", project)) => {
                let made = self.as_another(Request::CreateThread {
                    host: self.host.device()?,
                    cwd: self.project(project)?.display().to_string(),
                })?;
                match made {
                    Answer::Thread(thread) => Ok(thread.id.0),
                    other => Err(format!("a new chat was answered {other:?}").into()),
                }
            }
            None if command == "open-terminal" => self.answer("open-terminal koyo"),
            Some(("open-terminal", project)) => {
                let opened = self.as_another(Request::OpenTerminal {
                    host: self.host.device()?,
                    worktree: self.project(project)?,
                })?;
                match opened {
                    Answer::Terminal(record) => Ok(record.handle.0),
                    other => Err(format!("a new terminal was answered {other:?}").into()),
                }
            }
            Some(("close-terminal", handle)) => self.closed(Request::Terminal {
                host: self.host.device()?,
                terminal: Handle(handle.to_owned()),
                act: Act::Close,
            }),
            Some(("close-chat", thread)) => self.closed(Request::CloseThread {
                host: self.host.device()?,
                thread: ThreadId(thread.to_owned()),
            }),
            Some(("say-chat", said)) => {
                let (thread, text) = said.split_once(' ').ok_or("say-chat <thread> <text>")?;
                self.as_another(Request::Send {
                    host: self.host.device()?,
                    thread: ThreadId(thread.to_owned()),
                    text: text.to_owned(),
                    files: Vec::new(),
                })
                .map(|_| "said".to_owned())
            }
            None if command == "mac-split" => {
                self.mac.split_here();
                Ok("split".to_owned())
            }
            Some(("mac-tab", handle)) => {
                self.mac.show_first(handle);
                Ok("shown".to_owned())
            }
            Some(("mac-heard", operation)) => {
                let call = (self.mac.answered(operation, HEARD_WITHIN))
                    .ok_or_else(|| format!("the Mac wasn't asked {operation}"))?;
                let caller = format!("{:?}", call.caller);
                Ok(serde_json::json!({ "input": call.input, "caller": caller }).to_string())
            }
            _ => Err(format!("no command {command:?}").into()),
        }
    }

    /// The folder of the project called `name`.
    fn project(&self, name: &str) -> Result<PathBuf, Failed> {
        let path = self.projects.get(name).ok_or_else(|| format!("no project {name}"))?;
        Ok(path.clone())
    }

    /// Asks `request` of the phone that joined last, as another of the person's devices would.
    fn as_another(&self, request: Request) -> Result<Answer, Failed> {
        let phone = self
            .joined
            .last()
            .ok_or("no other device joined to ask it")?;
        Ok(phone.request(request)?)
    }

    /// Closes what `request` names as another device would.
    fn closed(&self, request: Request) -> Result<String, Failed> {
        self.as_another(request).map(|_| "closed".to_owned())
    }

    /// Removes the device called `name` from the pool, as `koyo remote remove` does on a host.
    fn remove(&self, name: &str) -> Result<(), Failed> {
        let gateway = self.host.gateway()?;
        let member = (gateway.members()?.into_iter())
            .find(|member| member.name == name && !member.this_device)
            .ok_or_else(|| format!("no device {name} in the pool"))?;
        gateway.remove_device(member.device)?;
        Ok(())
    }

    /// A phone called `name` joins the pool with a code the host shows.
    fn join(&mut self, name: &str) -> Result<(), Failed> {
        let folder = (self.host.root())
            .join("joined")
            .join(self.joined.len().to_string());
        let config = Config::new(folder, name.parse()?, crate::build()?);
        let seed = koyo_gateway_control::random::<32>()?;
        let phone = Phone::start(&seed, config, |_| {})?;
        phone.join(&self.host.code(CODE_LIFETIME)?)?;
        self.joined.push(phone);
        Ok(())
    }
}
