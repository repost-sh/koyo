//! What a test sees of a place's execs on the stand-in Incus (`koyo_incus::testing`), as the
//! stand-in received them: each one's program, once the place's own first steps are done, and
//! the environment the file its first step read gave it, which went to the stand-in through its
//! files API; built with the `testing` feature.

use koyo_incus::Config;
use koyo_incus::testing::{Exec, Request, Standin};

use crate::given::{PROFILE_ASIDE, RECORD, RECORD_PROFILE_ASIDE, RUN, SH};
use crate::recorded::{BASH, LOGIN, LOGIN_PROFILE_ASIDE, SETSID};

/// An exec of a place's, as the stand-in was asked for it.
#[derive(Clone, Debug)]
pub struct Ran {
    /// What its request said.
    pub exec: Exec,
    /// Its program and that program's arguments, after the place's own first steps.
    pub program: Vec<String>,
    /// The path of the file its first step read its environment from; none for an exec given
    /// none, a signal's.
    pub given: Option<String>,
    /// The environment that file gave it.
    pub environment: Config,
}

/// The execs `standin` was asked for, in order.
pub fn ran(standin: &Standin) -> Vec<Ran> {
    let requests = standin.requests();
    let execs = standin.execs().into_iter();
    execs.map(|exec| ran_of(exec, &requests)).collect()
}

/// `exec`, with what `requests` wrote of its environment.
fn ran_of(exec: Exec, requests: &[Request]) -> Ran {
    let (given, program) = steps(&exec.argv);
    let written = given.and_then(|path| {
        let pushed = requests.iter().rev().find(|request| {
            request.method == "POST" && request.query("path").as_deref() == Some(path)
        });
        pushed.map(|request| request.body.clone())
    });
    Ran {
        program: program.to_vec(),
        given: given.map(str::to_owned),
        environment: written.map_or_else(Config::new, |script| read(&script)),
        exec,
    }
}

/// The file the place's first step in `argv` reads, and the program `argv` then runs; none, and
/// `argv` whole, for an exec that has no such step.
fn steps(argv: &[String]) -> (Option<&str>, &[String]) {
    let unled = match argv {
        [setsid, wait, rest @ ..] if setsid == SETSID && wait == "-w" => rest,
        _ => argv,
    };
    let [sh, c, step, given, rest @ ..] = unled else {
        return (None, argv);
    };
    if sh != SH || c != "-c" {
        return (None, argv);
    }
    let rest = match step.as_str() {
        RUN | PROFILE_ASIDE => rest,
        RECORD | RECORD_PROFILE_ASIDE => rest.get(1..).unwrap_or_default(),
        _ => return (None, argv),
    };
    let program = match rest {
        [bash, l, c, login, name, program @ ..]
            if bash == BASH
                && l == "-l"
                && c == "-c"
                && (login == LOGIN || login == LOGIN_PROFILE_ASIDE)
                && name == "bash" =>
        {
            program
        }
        _ => rest,
    };
    (Some(given.as_str()), program)
}

/// The variables the script the place writes, one `export` of every variable, sets.
fn read(script: &[u8]) -> Config {
    let script = String::from_utf8_lossy(script);
    let mut environment = Config::new();
    let mut rest = script.strip_prefix("export").unwrap_or_default();
    while let Some(quoted) = rest.strip_prefix(" \\\n'") {
        let mut word = String::new();
        let mut left = quoted;
        while let Some(character) = left.chars().next() {
            if let Some(after) = left.strip_prefix(r"'\''") {
                word.push('\'');
                left = after;
            } else if let Some(after) = left.strip_prefix('\'') {
                left = after;
                break;
            } else {
                word.push(character);
                left = &left[character.len_utf8()..];
            }
        }
        if let Some((name, value)) = word.split_once('=') {
            environment.insert(name.to_owned(), value.to_owned());
        }
        rest = left;
    }
    environment
}
