//! A request's target against the reach of the client that asks (`contained::TermReach`): a
//! client of the daemon's own socket reaches every terminal, every worktree and the daemon
//! itself, as it always has; a held client its worktree's terminals alone. What a held client
//! names elsewhere is refused before anything is read of it, never looked for: another worktree
//! `scope_denied`, another worktree's terminal as one that doesn't exist.

use std::path::PathBuf;
use std::sync::Arc;

use koyo_term_control::{
    ErrorCode, Handle, Place, Program, ProgramReach, ProtocolError, Selector, TerminalRecord,
    TerminalSummary, WorktreeRef,
};

use crate::connection::Client;
use crate::contained::{Held, TermReach};
use crate::server::{Daemon, Found, no_longer_kept};
use crate::session::Remains;
use crate::worktree;

/// A terminal a client reaches, made here alone: from a handle the client named, once its
/// terminal is found in the client's reach, open or closed a moment ago. Whatever acts on one
/// terminal takes one.
pub struct Terminal {
    handle: Handle,
    reached: Reached,
}

/// What a client reaches of a terminal.
pub enum Reached {
    /// It's open, its program running or not: as a list shows it.
    Open(Box<TerminalSummary>),
    /// It was closed a moment ago: what it left.
    Closed(Arc<Remains>),
}

impl Terminal {
    pub fn handle(&self) -> &Handle {
        &self.handle
    }

    pub fn reached(&self) -> &Reached {
        &self.reached
    }
}

/// The terminal `handle` in `client`'s reach, open or closed a moment ago. A client of the
/// daemon's socket reaches any, and is told when it was closed and what it left let go; a held
/// client only one it sees ([`sees`]), and is told of any other as of one that doesn't exist.
pub fn terminal(daemon: &Daemon, client: &Client, handle: Handle) -> Result<Terminal, ProtocolError> {
    let reached = match daemon.find(&handle) {
        Found::Open(summary) => Reached::Open(summary),
        Found::Closed(remains) => Reached::Closed(remains),
        Found::Gone if matches!(client.reach, TermReach::Daemon) => {
            return Err(no_longer_kept(&handle));
        }
        Found::Gone | Found::Unknown => return Err(no_terminal(&handle)),
    };
    let record = match &reached {
        Reached::Open(summary) => &summary.record,
        Reached::Closed(remains) => &remains.summary.record,
    };
    if sees(client, record) {
        Ok(Terminal { handle, reached })
    } else {
        Err(no_terminal(&handle))
    }
}

/// That the daemon has no terminal `handle`, or none its asker may know of.
pub(crate) fn no_terminal(handle: &Handle) -> ProtocolError {
    ProtocolError::new(ErrorCode::TerminalNotFound, format!("no terminal {handle}"))
}

/// Whether `client` sees `terminal`, in its lists and its events and to act on: a client of the
/// daemon's socket every one; a held client one of its worktree's that runs in its place, never
/// a chat's CLI, which runs on the host.
pub fn sees(client: &Client, terminal: &TerminalRecord) -> bool {
    match &client.reach {
        TermReach::Daemon => true,
        TermReach::Worktree(held) => {
            held.has(terminal.worktree.as_ref()) && terminal.reach() == ProgramReach::Place
        }
    }
}

/// The worktree a list of terminals covers, `None` for every one: for a client of the daemon's
/// socket the one `selector` names, from where its hello says it is, or every one; for a held
/// client its own, which any selector must name.
pub fn listed(
    daemon: &Daemon,
    client: &Client,
    selector: Option<&Selector>,
) -> Result<Option<PathBuf>, ProtocolError> {
    match (&client.reach, selector) {
        (TermReach::Daemon, None) => Ok(None),
        (TermReach::Daemon, Some(selector)) => {
            let known = daemon.registry.lock().known_worktrees();
            let places = &daemon.host.places;
            worktree::resolve(places, Some(selector), client.cwd.as_deref(), &known)
                .map(|worktree| Some(worktree.path))
        }
        (TermReach::Worktree(held), selector) => {
            let selector = selector.unwrap_or(&Selector::Current);
            select(daemon, held, selector).map(|worktree| Some(worktree.path))
        }
    }
}

/// Whether `client` reaches the daemon as a whole: its theme, its diagnostics, its stop.
pub fn whole(client: &Client) -> Result<(), ProtocolError> {
    match &client.reach {
        TermReach::Daemon => Ok(()),
        TermReach::Worktree(held) => Err(denied(
            held,
            "the daemon as a whole is no worktree's",
        )),
    }
}

/// The worktree a terminal opened at `place` is of, `None` for none, and the folder it starts
/// in. For a client of the daemon's socket, as it always was: `Current` and `Main` from the
/// place's folder, else from where the client's hello says it is, and a folder in no checkout
/// makes a terminal of no worktree there. For a held client, its own worktree, which the
/// selector must name, started at its root or in a folder inside it, absolute and plain.
pub fn place(
    daemon: &Daemon,
    client: &Client,
    place: &Place,
) -> Result<(Option<WorktreeRef>, PathBuf), ProtocolError> {
    let held = match &client.reach {
        TermReach::Daemon => return placed(daemon, client, place),
        TermReach::Worktree(held) => held,
    };
    let (selector, cwd) = match place {
        Place::Worktree { selector, cwd } => (selector, cwd),
        Place::NoWorktree { cwd: _ } => {
            return Err(denied(held, "a terminal of no worktree is none of them"));
        }
    };
    let worktree = select(daemon, held, selector)?;
    let cwd = match cwd {
        None => worktree.path.clone(),
        Some(cwd) if worktree::inside(cwd, held.folder()) => cwd.clone(),
        Some(cwd) => return Err(denied(held, &format!("{} isn't in it", cwd.display()))),
    };
    Ok((Some(worktree), cwd))
}

fn placed(
    daemon: &Daemon,
    client: &Client,
    place: &Place,
) -> Result<(Option<WorktreeRef>, PathBuf), ProtocolError> {
    let (selector, cwd) = match place {
        Place::NoWorktree { cwd } => return Ok((None, cwd.clone())),
        Place::Worktree { selector, cwd } => (selector, cwd),
    };
    let known = daemon.registry.lock().known_worktrees();
    let from = cwd.as_deref().or(client.cwd.as_deref());
    match worktree::resolve(&daemon.host.places, Some(selector), from, &known) {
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

/// Whether `client` may start `program`: a held client only what runs in its terminal's place,
/// never a chat's CLI, which runs on the host and is the agent host's to start.
pub fn program(client: &Client, program: &Program) -> Result<(), ProtocolError> {
    match (&client.reach, program.reach()) {
        (TermReach::Daemon, _) | (TermReach::Worktree(_), ProgramReach::Place) => Ok(()),
        (TermReach::Worktree(held), ProgramReach::Host) => Err(denied(
            held,
            "a chat's program is the agent host's to start",
        )),
    }
}

/// Whether `client` may run `record`'s terminal again, judged by the program that would run:
/// `asked`, or with none asked, what the terminal ran, a chat's CLI when it ran one.
pub fn again(
    client: &Client,
    asked: Option<&Program>,
    record: &TerminalRecord,
) -> Result<(), ProtocolError> {
    match (asked, &client.reach, record.reach()) {
        (Some(asked), _, _) => program(client, asked),
        (None, TermReach::Daemon, _) | (None, TermReach::Worktree(_), ProgramReach::Place) => Ok(()),
        (None, TermReach::Worktree(held), ProgramReach::Host) => Err(denied(
            held,
            "a chat's program is the agent host's to start",
        )),
    }
}

/// The held worktree, which `selector` must name: `current` always; `main` when it is its
/// repository's main checkout; a path in it; its branch; its folder's name.
fn select(daemon: &Daemon, held: &Held, selector: &Selector) -> Result<WorktreeRef, ProtocolError> {
    let folder = held.folder();
    let named = match selector {
        Selector::Current | Selector::Main | Selector::Branch(_) => true,
        Selector::Path(path) => worktree::inside(path, folder),
        Selector::Name(name) => folder.file_name().is_some_and(|own| own == name.as_str()),
    };
    if !named {
        return Err(denied(held, &elsewhere(selector)));
    }
    let worktree = worktree::discover(&daemon.host.places, folder)
        .filter(|worktree| worktree.path == folder)
        .ok_or_else(|| {
            ProtocolError::new(
                ErrorCode::WorktreeNotFound,
                format!("{} isn't a git checkout", folder.display()),
            )
        })?;
    let named = match selector {
        Selector::Main => worktree.is_main(),
        Selector::Branch(branch) => worktree.branch.as_deref() == Some(branch.as_str()),
        Selector::Current | Selector::Path(_) | Selector::Name(_) => true,
    };
    if named {
        Ok(worktree)
    } else {
        Err(denied(held, &elsewhere(selector)))
    }
}

/// That `selector`, as a caller writes it, names a worktree other than the held one.
fn elsewhere(selector: &Selector) -> String {
    let said = match selector {
        Selector::Current => "current".to_owned(),
        Selector::Main => "main".to_owned(),
        Selector::Path(path) => format!("path:{}", path.display()),
        Selector::Branch(branch) => format!("branch:{branch}"),
        Selector::Name(name) => format!("name:{name}"),
    };
    format!("{said} names another worktree")
}

/// The refusal of what isn't in `held`'s worktree, `why`.
fn denied(held: &Held, why: &str) -> ProtocolError {
    ProtocolError::new(
        ErrorCode::ScopeDenied,
        format!(
            "this connection reaches the terminals of {} alone: {why}",
            held.folder().display()
        ),
    )
}
