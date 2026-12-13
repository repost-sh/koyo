//! `Open`: what a client asks of a new terminal, by what it wants rather than how it's built.
//! The host names it and builds its command from what is the host's own, its shell, its
//! `koyo` and its data folder (`docs/remote.md` 6.5), so a client on another machine never
//! names a path of its own for the host to run. Which worktree it's of is the client's to say,
//! by `Place`: one a selector names, or none, which the host never files under a checkout.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::terminal::{CliChat, NameFrom, Selector, Size};

/// What `Open` does when the name is taken in the worktree.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IfExists {
    #[default]
    Attach,
    Error,
}

/// What a terminal `Open` finds or makes is called.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Naming {
    /// This name: a terminal the worktree has by it is the one opened, as `if_exists` says.
    Exactly(String),
    /// This, or, when the worktree has a terminal by it, this and the next free number after
    /// it: `dev`, `dev-2`. Always a new terminal.
    After(String),
    /// After the host's shell, as `After` names: `zsh`, `zsh-2`.
    Shell,
}

impl Naming {
    /// Where the name of a terminal it opens comes from: given, when asked for exactly; else
    /// made from what the terminal runs.
    pub fn name_from(&self) -> NameFrom {
        match self {
            Naming::Exactly(_) => NameFrom::Given,
            Naming::After(_) | Naming::Shell => NameFrom::Made,
        }
    }
}

/// What a new terminal runs.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Program {
    /// The host's login shell.
    Shell,
    /// A command line, run by the host's shell as a login shell: `[shell, "-lc", line]`.
    Line(String),
    /// A program and its arguments, as given.
    Argv { program: String, args: Vec<String> },
    /// A chat in a provider's own CLI (`docs/chat.md`), which the host's own `koyo` runs on
    /// its own data folder.
    Chat(CliChat),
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
}

/// Which worktree a new terminal is of, and the folder it starts in.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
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

/// `Open`: find or make a terminal in a worktree, or in none.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpenRequest {
    pub place: Place,
    pub name: Naming,
    /// What it runs, a new terminal and one run again (`respawn`) alike; none asked, a new one
    /// runs the host's login shell, and one run again what it ran.
    pub program: Option<Program>,
    pub env: BTreeMap<String, String>,
    /// Whether its program runs as the account in use; left out, it does.
    #[serde(default)]
    pub account: Account,
    pub size: Option<Size>,
    pub labels: BTreeSet<String>,
    /// What a name given `Naming::Exactly` does when the worktree has a terminal by it.
    pub if_exists: IfExists,
    /// Start the process again when the terminal named exactly exists but its process has
    /// exited: the program asked, or what it ran when none is.
    pub respawn: bool,
    /// Opened for a held seat of its worktree, a chat on a server acting in the person's window:
    /// a new terminal counts against the worktree's `HELD_TERMINALS` with what its held clients
    /// open. A client of `contained.sock` is held whatever it asks; one of the daemon's own
    /// socket, the app, says so for a seat. Left out, it isn't.
    #[serde(default)]
    pub held: bool,
}

impl OpenRequest {
    /// A request for `program` called as `name` at `place`, with nothing else asked: no
    /// environment of its own, run as the account in use, the daemon's size, no labels; a
    /// terminal by the name exactly is attached to, and its process isn't started again.
    pub fn new(place: Place, name: Naming, program: Program) -> OpenRequest {
        OpenRequest {
            place,
            name,
            program: Some(program),
            env: BTreeMap::new(),
            account: Account::InUse,
            size: None,
            labels: BTreeSet::new(),
            if_exists: IfExists::Attach,
            respawn: false,
            held: false,
        }
    }
}
