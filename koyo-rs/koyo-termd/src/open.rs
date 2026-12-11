//! `Open`: find the terminal called by a name in a worktree, or make it, or run it again; or
//! make one named after something, the next free name, which the daemon picks under the
//! registry's lock so two opens at once get two names. What it runs the daemon builds from
//! what is the host's own (`host.rs`). `docs/terminals.md` 5.2, `docs/remote.md` 6.5.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use koyo_place::Places;
use koyo_term_control::{
    Control, ErrorCode, ErrorDetails, EventKind, Handle, IfExists, Naming, OpenRequest, Place,
    Program, ProtocolError, ResponseBody, Status, TerminalRecord, WorktreeRef, now_ms,
};

use crate::connection::Client;
use crate::server::Daemon;
use crate::session::{self, Cmd, Reply};
use crate::worktree;

/// `Some(body)` to answer now; `None` when a session was asked and will answer itself.
pub fn open(
    daemon: &Arc<Daemon>,
    client: &Arc<Client>,
    req: u32,
    open: OpenRequest,
) -> Result<Option<ResponseBody>, ProtocolError> {
    if let Naming::Exactly(name) | Naming::After(name) = &open.name {
        valid_name(name)?;
    }
    let known = daemon.registry.lock().known_worktrees();
    let places = &daemon.host.places;
    let (worktree, cwd) = placed(places, &open.place, client.cwd.as_deref(), &known)?;
    let worktree_path = worktree.as_ref().map(|worktree| worktree.path.clone());
    let base = match &open.name {
        Naming::Exactly(name) => {
            let existing = (daemon.registry.lock())
                .by_name(worktree_path.as_deref(), name)
                .cloned();
            let Some(existing) = existing else {
                return start(daemon, client, (worktree, cwd), name.clone(), open).map(Some);
            };
            if open.if_exists == IfExists::Error {
                return Err(ProtocolError::new(
                    ErrorCode::NameTaken,
                    format!("{} already has a terminal called {name}", place(&existing)),
                )
                .with_details(ErrorDetails::Existing {
                    handle: existing.handle,
                }));
            }
            return reopen(daemon, client, req, existing, (open.respawn, open.program));
        }
        Naming::After(base) => base.clone(),
        Naming::Shell => daemon.host.shell_name(&cwd),
    };
    let held = Held::free(daemon, worktree_path, &base);
    valid_name(&held.name)?;
    let name = held.name.clone();
    let opened = start(daemon, client, (worktree, cwd), name, open);
    drop(held);
    opened.map(Some)
}

/// The worktree a terminal at `place` is of, `None` for none, and the folder it starts in, from
/// where the client is, `client_cwd`, and the worktrees the daemon knows.
fn placed(
    places: &Places,
    place: &Place,
    client_cwd: Option<&Path>,
    known: &[WorktreeRef],
) -> Result<(Option<WorktreeRef>, PathBuf), ProtocolError> {
    let (selector, cwd) = match place {
        Place::NoWorktree { cwd } => return Ok((None, cwd.clone())),
        Place::Worktree { selector, cwd } => (selector, cwd),
    };
    match worktree::resolve(places, Some(selector), cwd.as_deref().or(client_cwd), known) {
        Ok(worktree) => {
            let start = cwd.clone().unwrap_or_else(|| worktree.path.clone());
            Ok((Some(worktree), start))
        }
        Err(error) if error.code == ErrorCode::WorktreeRequired => {
            cwd.clone().map(|cwd| (None, cwd)).ok_or(error)
        }
        Err(error) => Err(error),
    }
}

/// A name held in the registry for a terminal starting, let go once it's the terminal's or
/// the terminal didn't start.
struct Held<'a> {
    daemon: &'a Daemon,
    worktree: Option<PathBuf>,
    name: String,
}

impl Held<'_> {
    fn free<'a>(daemon: &'a Daemon, worktree: Option<PathBuf>, base: &str) -> Held<'a> {
        let name = (daemon.registry.lock()).hold_free_name(worktree.as_deref(), base);
        Held {
            daemon,
            worktree,
            name,
        }
    }
}

impl Drop for Held<'_> {
    fn drop(&mut self) {
        (self.daemon.registry.lock()).let_go(self.worktree.as_deref(), &self.name);
    }
}

/// Makes a terminal called `name` of `worktree`, started in `cwd`, running what `open` asks,
/// which the host builds, in the theme of the client that opened it.
fn start(
    daemon: &Arc<Daemon>,
    client: &Arc<Client>,
    (worktree, cwd): (Option<WorktreeRef>, PathBuf),
    name: String,
    open: OpenRequest,
) -> Result<ResponseBody, ProtocolError> {
    let program = open.program.unwrap_or(Program::Shell);
    let (command, chat) = daemon.host.command(program, &cwd);
    let name_from = open.name.name_from();
    let record = TerminalRecord {
        handle: Handle::generate(),
        worktree,
        name,
        title: None,
        cwd,
        command,
        env: open.env,
        account: open.account,
        size: open.size.unwrap_or_default(),
        labels: open.labels,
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
        chat,
        name_from,
    };
    let handle = record.handle.clone();
    let record = run(daemon, client, record)?;
    daemon.broadcast(
        &handle,
        &EventKind::Opened {
            terminal: Box::new(record.clone()),
        },
    );
    log::info!("{handle} opened: {} in {}", record.name, place(&record));
    Ok(ResponseBody::Opened {
        terminal: Box::new(record),
        existed: false,
    })
}

/// A terminal that exists: as it is, or, when asked to `respawn` and it has exited, run again,
/// running `program` where one is asked. One run again that ended with the daemon before is
/// said opened to every client, as it was first.
fn reopen(
    daemon: &Arc<Daemon>,
    client: &Arc<Client>,
    req: u32,
    existing: TerminalRecord,
    (respawn, program): (bool, Option<Program>),
) -> Result<Option<ResponseBody>, ProtocolError> {
    let handle = existing.handle.clone();
    if let Some(session) = daemon.session(&handle) {
        let live = session.live.record.lock().clone().unwrap_or(existing);
        if respawn && live.pid.is_none() {
            let live = asked(daemon, live, program);
            let theme = *session.live.theme.lock();
            let launch = session::launch(daemon, &live, theme)?;
            session
                .tx
                .send(Cmd::Respawn {
                    launch,
                    runs: (live.command, live.chat),
                    reply: Reply::new(Arc::clone(client), req),
                })
                .map_err(|_gone| {
                    ProtocolError::new(ErrorCode::Internal, "the terminal's thread is gone")
                })?;
            return Ok(None);
        }
        return Ok(Some(ResponseBody::Opened {
            terminal: Box::new(live),
            existed: true,
        }));
    }
    if !respawn {
        return Ok(Some(ResponseBody::Opened {
            terminal: Box::new(existing),
            existed: true,
        }));
    }
    let record = TerminalRecord {
        incarnation: existing.incarnation + 1,
        exit: None,
        ..asked(daemon, existing, program)
    };
    let record = run(daemon, client, record)?;
    daemon.broadcast(
        &handle,
        &EventKind::Opened {
            terminal: Box::new(record.clone()),
        },
    );
    Ok(Some(ResponseBody::Opened {
        terminal: Box::new(record),
        existed: true,
    }))
}

/// `record`, running `program` in its folder where one is asked, which the host builds; as it
/// is where none is.
fn asked(daemon: &Daemon, record: TerminalRecord, program: Option<Program>) -> TerminalRecord {
    let Some(program) = program else {
        return record;
    };
    let (command, chat) = daemon.host.command(program, &record.cwd);
    TerminalRecord {
        command,
        chat,
        ..record
    }
}

/// Starts `record`'s program in the theme of `client`, who opened it or asked for it again, and
/// keeps its session: what starts it is built first, then started with the daemon's leave, which
/// its stop takes away. What the session keeps of the terminal is returned.
fn run(
    daemon: &Arc<Daemon>,
    client: &Client,
    record: TerminalRecord,
) -> Result<TerminalRecord, ProtocolError> {
    let theme = client.theme();
    let launch = session::launch(daemon, &record, theme)?;
    let record = session::start(daemon.starting()?, launch, record, theme)?;
    daemon.persist();
    Ok(record)
}

/// `[a-z0-9][a-z0-9-]{0,31}`.
pub fn valid_name(name: &str) -> Result<(), ProtocolError> {
    if koyo_term_control::terminal::is_terminal_name(name) {
        Ok(())
    } else {
        Err(ProtocolError::new(
            ErrorCode::InvalidArgument,
            format!(
                "{name:?} isn't a terminal name: lowercase letters, digits and dashes, up to 32, starting with a letter or digit"
            ),
        ))
    }
}

fn place(record: &TerminalRecord) -> String {
    record.worktree.as_ref().map_or_else(
        || record.cwd.display().to_string(),
        WorktreeRef::display_name,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_follow_the_rule() {
        assert!(valid_name("tests").is_ok());
        assert!(valid_name("dev-server-2").is_ok());
        assert!(valid_name("1").is_ok());
        assert!(valid_name("").is_err());
        assert!(valid_name("-x").is_err());
        assert!(valid_name("Tests").is_err());
        assert!(valid_name("a b").is_err());
        assert!(valid_name(&"a".repeat(33)).is_err());
    }
}
