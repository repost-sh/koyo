//! `Open`: what a client asks of a new terminal, by what it wants rather than how it's built.
//! The host builds its command from what is the host's own, its shell, its `koyo` and its data
//! folder, so a client on another machine never names a path of its own for the host to run.
//! Which worktree it's of is the client's to say, by `Place`: one a selector names, or none,
//! which the host never files under a checkout. A chat's or a process's terminal is found by
//! what it runs: the one of its worktree that runs that chat or process.

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::terminal::{CliChat, CloseAfterExit, Selector, Size};

/// What a new terminal runs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Program {
    /// The host's login shell.
    Shell,
    /// A command line, run by the host's shell as a login shell: `[shell, "-lc", line]`.
    Line(String),
    /// The host's login shell, a command line typed into it once it's at its prompt, as a
    /// person types one: it goes into the shell's history, and the shell stays when it's done.
    Typed(String),
    /// A program and its arguments, as given.
    Argv { program: String, args: Vec<String> },
    /// A chat in a provider's own CLI, which the host's own `koyo` runs on
    /// its own data folder.
    Chat(CliChat),
    /// A process of the worktree's `.koyo/koyo.yml`, called `process` there: `line`, run as
    /// `Line` runs it.
    Process { process: String, line: String },
}

impl Program {
    /// `argv`'s program and its arguments, or the login shell when it names none.
    pub fn argv(argv: Vec<String>) -> Program {
        let mut argv = argv.into_iter();
        match argv.next() {
            Some(program) => Program::Argv {
                program,
                args: argv.collect(),
            },
            None => Program::Shell,
        }
    }

    /// What a terminal running it runs, as a person reads it (`TerminalRecord::runs`), `shell`
    /// being the name of the login shell where it runs.
    pub fn runs(&self, shell: &str) -> String {
        match self {
            Program::Shell => shell.to_owned(),
            Program::Line(line) | Program::Typed(line) | Program::Process { line, .. } => {
                line.clone()
            }
            Program::Argv { program, args } => {
                (std::iter::once(program).chain(args).map(String::as_str))
                    .collect::<Vec<_>>()
                    .join(" ")
            }
            Program::Chat(chat) => chat.provider.clone(),
        }
    }
}

/// Which worktree a new terminal is of, and the folder it starts in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Place {
    /// Of the worktree `selector` names, started in `cwd`, else at its root. `Current` and
    /// `Main` read `cwd`, else the client's own folder; a `cwd` in no checkout makes it a
    /// terminal of no worktree, started there.
    Worktree {
        selector: Selector,
        cwd: Option<PathBuf>,
    },
    /// Of no worktree, started in `cwd`: the host never files it under a checkout, whichever
    /// one `cwd` is in.
    NoWorktree { cwd: PathBuf },
}

impl Place {
    /// Of the worktree `selector` names, started at its root.
    pub fn worktree(selector: Selector) -> Place {
        Place::Worktree {
            selector,
            cwd: None,
        }
    }
}

/// Whether a new terminal's program runs as the pool's Claude account in use.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Account {
    /// It does: it's given what the host gives every program it starts
    /// (`koyo_gateway_control::start`), the account's token.
    #[default]
    InUse,
    /// It's given none of it, and a Claude Code there runs on its own login: as
    /// `claude setup-token` does, which signs in as whichever account the person picks.
    Withheld,
}

/// `Open`: make a terminal in a worktree, or in none; or find the one of a chat or a process,
/// run again when its program ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpenRequest {
    pub place: Place,
    /// What it runs; none asked, the host's login shell.
    pub program: Option<Program>,
    pub env: BTreeMap<String, String>,
    /// Whether its program runs as the account in use; left out, it does.
    pub account: Account,
    pub size: Option<Size>,
    /// When its daemon closes it once its program ended; left out, never.
    pub close_after_exit: CloseAfterExit,
}

impl OpenRequest {
    /// A request for `program` at `place`, with nothing else asked: no environment of its own,
    /// run as the account in use, the daemon's size, never closed for its program ending.
    pub fn new(place: Place, program: Program) -> OpenRequest {
        OpenRequest {
            place,
            program: Some(program),
            env: BTreeMap::new(),
            account: Account::InUse,
            size: None,
            close_after_exit: CloseAfterExit::Never,
        }
    }
}
