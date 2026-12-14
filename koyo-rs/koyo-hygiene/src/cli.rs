use std::ffi::OsString;
use std::path::PathBuf;

pub const USAGE: &str = "koyo-hygiene [--fix] [PATHS] | --prune | --stats

Holds Koyo's source to four rules. Rust (.rs), TypeScript (.ts, .tsx) and Swift (.swift) have
no plain comments. No import between the koyo crate's top-level modules closes a new cycle:
koyo-rs/module-edges.txt lists the edges on a cycle today, and only shrinks. The shipped builds
of the koyo crate, the browser host and koyo-host read files, probe paths, start and wait on
processes, and wait on an executor or a park only where a `Blocking` is in scope: in a function
that takes one, or in the closure a crate's blocking.rs's spawn, thread, on_quit, at_launch (the
crate root's alone) or in_test lends one to, and Blocking::lent is called in a crate's own
blocking.rs alone; koyo-host/src/logs/sink.rs may block anywhere. koyo-rs/blocking-debt.txt,
koyo-rs/blocking-debt-browser-host.txt and koyo-rs/blocking-debt-host.txt list each crate's files
that still make such calls outside one, with how many each makes, and only shrink. No string a
person may read has an ellipsis, U+2026 or three dots: the strings of each workspace crate's
build, tests left out, of the agent host's src and of the phone app's source, and the words of
the scripts a build carries by include_str!, but for a log line and another program's argument.
With no argument it checks all four, the comments in the koyo-rs/koyo, koyo-rs/koyo-*, koyo-js
and koyo-swift files git lists.
A PATH is one file, or a folder searched for those files, whose comments alone are checked.
--fix deletes every plain comment it can prove is only a comment; // SAFETY: comments stay, and
the // swift-tools-version: line a Swift package's manifest starts with.
--prune takes the edges no longer on a cycle off koyo-rs/module-edges.txt, and lowers each
count on the blocking lists to what its file holds, taking off the files that hold none.
--stats prints the import graph's size, its largest cycle, and the edges on a cycle with the
fewest import sites: the cheapest cuts; then how many blocking calls are made where a Blocking
is in scope, and how many are owed, in how many files.
Exit 0 when nothing is left to report, 1 when findings remain, 2 when the tool itself failed.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Check,
    Fix,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Command {
    /// No argument: the comment check over the files git lists, and the import and blocking
    /// checks.
    Everything,
    /// The comment check or fix over the PATHs, or over the files git lists when none is given.
    Comments {
        mode: Mode,
        paths: Vec<PathBuf>,
    },
    Prune,
    Stats,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Request {
    Run(Command),
    Help,
}

pub fn parse(arguments: impl IntoIterator<Item = OsString>) -> Result<Request, String> {
    let mut mode = Mode::Check;
    let mut alone = Vec::new();
    let mut paths = Vec::new();
    let mut only_paths_follow = false;
    for argument in arguments {
        match argument.to_str() {
            Some(_) if only_paths_follow => paths.push(PathBuf::from(argument)),
            Some("--") => only_paths_follow = true,
            Some("--fix") => mode = Mode::Fix,
            Some("--prune") => alone.push(Command::Prune),
            Some("--stats") => alone.push(Command::Stats),
            Some("--help" | "-h") => return Ok(Request::Help),
            Some(option) if option.starts_with('-') => {
                return Err(format!("unknown option {option}; see --help"));
            }
            _ => paths.push(PathBuf::from(argument)),
        }
    }
    let comments_only = mode == Mode::Fix || !paths.is_empty();
    let command = match alone.as_slice() {
        [] if comments_only => Command::Comments { mode, paths },
        [] => Command::Everything,
        [Command::Prune] if !comments_only => Command::Prune,
        [Command::Stats] if !comments_only => Command::Stats,
        _ => return Err("--prune and --stats each go alone; see --help".to_owned()),
    };
    Ok(Request::Run(command))
}
