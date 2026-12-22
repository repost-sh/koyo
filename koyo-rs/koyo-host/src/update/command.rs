//! `koyo update <version> <commit> <address> <sha256> <bytes> [--end-terminals]`
//! (`docs/remote.md` 7.6):
//! the update as a command, saying each of its steps on the standard output, a line at a time,
//! for whoever started it to pass on, and why it stopped on the standard error. Its exit:
//! [`UPDATED`] once installed or when the version runs already, [`FAILED`], [`USAGE`] for words
//! it doesn't take, and [`HELD`] while terminals or chats would end.

use std::fmt::Write as _;
use std::io::{self, Write};
use std::process::ExitCode;

use koyo_daemon::service::Manager;
use koyo_gateway_control::update::{Outcome, Step, Terminal};

use super::{Request, Update, of_this_install};
use crate::blocking::Blocking;
use crate::daemons::All;
use crate::remote::{END_TERMINALS, columns};

/// The command's word.
pub const UPDATE: &str = "update";
/// The exit once the version asked for is the one that runs.
pub const UPDATED: u8 = 0;
/// The exit when the update failed, saying why.
pub const FAILED: u8 = 1;
/// The exit for words the command doesn't take.
pub const USAGE: u8 = 2;
/// The exit when terminals run or chats are at work that the update would end.
pub const HELD: u8 = 3;

/// Reads the words after `update`; an error is the usage, or why a word can't be one.
pub fn parse(args: impl IntoIterator<Item = String>) -> Result<Request, String> {
    let mut words: Vec<String> = args.into_iter().collect();
    let end_terminals = words.iter().any(|word| word == END_TERMINALS);
    words.retain(|word| word != END_TERMINALS);
    let Ok([version, commit, address, sha256, bytes]) = <[String; 5]>::try_from(words) else {
        return Err(format!(
            "usage: koyo {UPDATE} <version> <commit> <address> <sha256> <bytes> [{END_TERMINALS}]"
        ));
    };
    let Ok(weighs) = bytes.parse::<u64>() else {
        return Err(format!("{bytes} isn't what an artifact of Koyo's weighs."));
    };
    Request::new((&version, &commit), &address, &sha256, weighs, end_terminals)
}

/// Runs `koyo update` as Koyo's `release`, given the words after it, on this install, its data
/// folder's daemons and this user's service manager.
pub fn main(args: impl Iterator<Item = String>, release: &str, may: Blocking<'_>) -> ExitCode {
    let request = match parse(args) {
        Ok(request) => request,
        Err(usage) => {
            let _ = writeln!(io::stderr(), "{usage}");
            return ExitCode::from(USAGE);
        }
    };
    let mut out = io::stdout();
    let ran = of_this_install(release, may, |update| update.run(&request, &mut out, may));
    match ran.unwrap_or_else(|sentence| Err(Halt::Failed(sentence))) {
        Ok(()) => ExitCode::from(UPDATED),
        Err(halt) => {
            let (code, sentence) = match halt {
                Halt::Held(sentence) => (HELD, sentence),
                Halt::Failed(sentence) => (FAILED, sentence),
            };
            let _ = writeln!(io::stderr(), "{sentence}");
            ExitCode::from(code)
        }
    }
}

/// Why `koyo update` stopped, as it says it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Halt {
    /// What it would end, one a line, and how to go ahead.
    Held(String),
    /// Why it couldn't, a sentence.
    Failed(String),
}

impl<M: Manager> Update<'_, M> {
    /// Updates as `request` asks, saying each step on `out` as `koyo update` does.
    pub fn run(
        &self,
        request: &Request,
        out: &mut impl Write,
        may: Blocking<'_>,
    ) -> Result<(), Halt> {
        let version = request.version();
        let outcome = {
            let mut tenths = 0;
            let mut say = |step: Step| {
                let _ = match step {
                    Step::Downloading { received: 0, .. } => {
                        writeln!(out, "Downloading Koyo {version}")
                    }
                    Step::Downloading { received, of } => {
                        let now = (received * 10).checked_div(of).unwrap_or(10);
                        if now <= tenths {
                            return;
                        }
                        tenths = now;
                        writeln!(out, "Downloaded {}%.", now * 10)
                    }
                    Step::Installed => writeln!(out, "Koyo {version} is installed."),
                    Step::Restarting(daemon) => writeln!(out, "Restarting {}", All::name(daemon)),
                    Step::Checking | Step::Unpacking | Step::Installing => return,
                };
            };
            self.update(request, &mut say, may)
        };
        match outcome {
            Outcome::Updated => Ok(()),
            Outcome::Current => {
                let _ = writeln!(out, "Koyo {version} is already installed.");
                Ok(())
            }
            Outcome::Held { terminals, chats } => Err(Halt::Held(held(&terminals, &chats))),
            Outcome::Failed(sentence) => Err(Halt::Failed(sentence)),
        }
    }
}

/// What an update held says: the terminals running here, one a line, the chats at work, and
/// how to go ahead.
pub(super) fn held(terminals: &[Terminal], chats: &[String]) -> String {
    let mut said = String::from("Updating Koyo ends ");
    if !terminals.is_empty() {
        said.push_str("the terminals running here:\n");
        let rows = (terminals.iter()).map(|terminal| (terminal.title.as_str(), &terminal.folder));
        said.push_str(&columns("  ", rows));
    }
    if !chats.is_empty() {
        said.push_str(if terminals.is_empty() { "" } else { "and " });
        said.push_str("the chats at work here:\n");
        for title in chats {
            let _ = writeln!(said, "  {title}");
        }
    }
    let _ = write!(said, "Add {END_TERMINALS} to go ahead.");
    said
}
