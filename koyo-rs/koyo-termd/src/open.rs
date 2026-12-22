//! `Open`: make a terminal, or find a chat's or a process's: the one of its worktree that runs
//! that chat or that process, run again when its program ended. `Respawn`: run a terminal again,
//! by its handle, once its program ended. What it runs the daemon builds from what is the host's
//! own (`host.rs`). Its place, what it runs and what runs again are each resolved against the
//! client's reach (`resolve`), and a terminal a held client starts counts against its worktree's
//! bound (`contained`).

use std::path::PathBuf;
use std::sync::Arc;

use koyo_term_control::{
    CloseAfterExit, Control, Handle, OpenRequest, Program, ProtocolError, Status, TerminalRecord,
    WorktreeRef, now_ms,
};

use crate::connection::Client;
use crate::request::Reply;
use crate::server::Daemon;
use crate::session::{self, Cmd};
use crate::{host, resolve};

/// Makes the terminal `open` asks for, or finds the chat's or the process's it asks for and runs
/// it again when its program ended, and answers `reply` with it, or has its session answer once
/// it ran it again; what's refused at once is returned.
pub fn open(
    daemon: &Arc<Daemon>,
    open: OpenRequest,
    reply: Reply<TerminalRecord>,
) -> Result<(), ProtocolError> {
    let client = &Arc::clone(&reply.client);
    if let Some(size) = open.size {
        session::sized(size)?;
    }
    let program = open.program.clone().unwrap_or(Program::Shell);
    resolve::program(client, &program)?;
    let (worktree, cwd) = resolve::place(daemon, client, &open.place)?;
    let found = {
        let registry = daemon.registry.lock();
        let at = worktree.as_ref().map(|worktree| worktree.path.as_path());
        match &program {
            Program::Chat(chat) => registry.of_chat(at, chat).cloned(),
            Program::Process { process, .. } => registry.of_process(at, process).cloned(),
            Program::Shell | Program::Line(_) | Program::Typed(_) | Program::Argv { .. } => None,
        }
    };
    if let Some(existing) = found {
        let again = (Some(program), open.close_after_exit);
        return respawn(daemon, (client, existing), again, reply);
    }
    reply.ok(start(daemon, client, (worktree, cwd), (program, open))?);
    Ok(())
}

/// Makes a terminal of `worktree`, started in `cwd` where it runs (`Host::place`), running
/// `program`, which the host builds, as `open` asks, in the theme of the client that opened it;
/// its session tells every client it opened.
fn start(
    daemon: &Arc<Daemon>,
    client: &Arc<Client>,
    (worktree, cwd): (Option<WorktreeRef>, PathBuf),
    (program, open): (Program, OpenRequest),
) -> Result<TerminalRecord, ProtocolError> {
    let runs_in = host::runs_in(worktree.as_ref(), &cwd);
    let (at, cwd) = daemon.host.place(&runs_in, &cwd);
    let built = daemon.host.build(program, &at, &cwd);
    let typed = built.typed.clone();
    let record = built.onto(TerminalRecord {
        handle: Handle::generate(),
        worktree,
        title: None,
        cwd,
        runs_in,
        command: Vec::new(),
        env: open.env,
        account: open.account,
        size: open.size.unwrap_or_default(),
        created_ms: now_ms(),
        created_by: client.actor.clone(),
        incarnation: 1,
        pid: None,
        exit: None,
        status: Status::Unknown,
        status_reason: String::new(),
        last_exit: None,
        progress: None,
        control: Control::default(),
        attached_clients: 0,
        last_output_ms: 0,
        pinned: None,
        chat: None,
        runs: String::new(),
        process: None,
        close_after_exit: open.close_after_exit,
        version: 0,
    });
    let handle = record.handle.clone();
    let record = run(daemon, client, record, typed)?;
    log::info!("{handle} opened: {} in {}", record.runs, place(&record));
    Ok(record)
}

/// Runs `existing`, a terminal `client` reaches, again once its program ended, running `program`
/// from then on where one is asked, closed `close_after_exit` once it ends again, as whoever runs
/// it again chooses, and answers `reply` with it; one whose program runs is answered as it is.
/// One run again that ended with the daemon before is said opened to every client by its new
/// session, as it was first.
pub fn respawn(
    daemon: &Arc<Daemon>,
    (client, existing): (&Arc<Client>, TerminalRecord),
    (program, close_after_exit): (Option<Program>, CloseAfterExit),
    reply: Reply<TerminalRecord>,
) -> Result<(), ProtocolError> {
    let handle = existing.handle.clone();
    if let Some(session) = daemon.session(&handle) {
        let live = session.live.record.lock().clone().unwrap_or(existing);
        if live.pid.is_some() {
            reply.ok(live);
            return Ok(());
        }
        resolve::again(client, program.as_ref(), &live)?;
        let built = built(daemon, &live, program);
        let theme = *session.live.theme.lock();
        let launch = session::launch(daemon, &built.clone().onto(live), theme)?;
        let respawn = Cmd::Respawn {
            launch,
            built,
            close_after_exit,
            reply,
        };
        if let Some(unsent) = daemon.send_to(&handle, respawn) {
            daemon.without_session(&handle, unsent);
        }
        return Ok(());
    }
    resolve::again(client, program.as_ref(), &existing)?;
    let built = built(daemon, &existing, program);
    let typed = built.typed.clone();
    let record = TerminalRecord {
        incarnation: existing.incarnation + 1,
        exit: None,
        close_after_exit,
        ..built.onto(existing)
    };
    let record = run(daemon, client, record, typed)?;
    reply.ok(record);
    Ok(())
}

/// What `record` runs from now on: `program`, which the host builds where it runs, where one is
/// asked; what it ran where none is, as a person reads it (`Host::ran`), typing nothing.
fn built(daemon: &Daemon, record: &TerminalRecord, program: Option<Program>) -> host::Built {
    match program {
        Some(program) => {
            let (at, cwd) = daemon.host.place(&record.runs_in, &record.cwd);
            daemon.host.build(program, &at, &cwd)
        }
        None => host::Built {
            command: record.command.clone(),
            chat: record.chat.clone(),
            process: record.process.clone(),
            runs: daemon.host.ran(record),
            typed: None,
        },
    }
}

/// Starts `record`'s program in the theme of `client`, who opened it or asked for it again, and
/// keeps its session, which types `typed` into it once it's at its prompt: what starts it is
/// built first, then started with the daemon's leave, which its stop takes away. What the session
/// keeps of the terminal is returned.
fn run(
    daemon: &Arc<Daemon>,
    client: &Client,
    record: TerminalRecord,
    typed: Option<String>,
) -> Result<TerminalRecord, ProtocolError> {
    let theme = client.theme();
    let launch = session::launch(daemon, &record, theme)?;
    let record = session::start(daemon.starting()?, launch, (record, typed), theme)?;
    daemon.persist();
    Ok(record)
}

fn place(record: &TerminalRecord) -> String {
    record.worktree.as_ref().map_or_else(
        || record.cwd.display().to_string(),
        WorktreeRef::display_name,
    )
}
