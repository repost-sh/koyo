//! Running a program in a container of Koyo's, as `koyo` (`docs/cloud.md` 3.3): Koyo's own
//! work, run plain and waited on ([`plain`]); the person's scripts, `install` and `start`, and
//! Compose on the project's compose files, run in a login shell, which loads the project's
//! environment, and waited on, what they leave running running on ([`login`]), Compose's lines
//! heard as it says them ([`login_heard`]);
//! a container of either of Koyo's projects reached by its name, and started for Koyo's execs
//! ([`boot`]).

use std::io::{BufRead as _, BufReader, Read, Write as _};
use std::path::Path;

use crossbeam_channel::Sender;
use koyo_incus::{Client, IncusError};
use koyo_place::{Config, Container, Exec, Layout, Place, Places, Run};

use super::run;

/// The most of what a program said that a failure keeps.
const TAIL: usize = 2000;
/// The most of what a script printed and said that its failure keeps: its last 64 KiB.
pub(crate) const OUTPUT: usize = 64 * 1024;

/// How a script ended: its exit status, and the end of what it printed, then what it said; of a
/// program run plain, the end of what it said.
pub struct Ran {
    pub status: i32,
    pub output: String,
}

/// Why a program run plain printed nothing to go on: it couldn't run, as the text says, or it
/// ran and ended as [`Ran`] says.
enum Unprinted {
    Unrun(String),
    Ended(Ran),
}

/// Starts the container `name` of the project `client` speaks for, laid out as `layout` says,
/// up (`run::up`), and readies it for Koyo's execs: the folder their files go in, made now it
/// runs (`docs/cloud.md` 3.3).
pub fn boot(client: &Client, layout: &Layout, name: &str) -> Result<Container, String> {
    run::up(client, name).map_err(|down| down.to_string())?;
    let container = container(client, layout, name)?;
    container.make_records().map_err(|error| error.to_string())?;
    Ok(container)
}

/// The container `name` of the project `client` speaks for, laid out as `layout` says.
pub fn container(client: &Client, layout: &Layout, name: &str) -> Result<Container, String> {
    let folder = Path::new(&layout.work).join(name);
    match Places::new(client.clone(), layout.clone()).of(&folder) {
        Place::Container(container) => Ok(container),
        Place::Here => Err(format!("{name} names no container.")),
    }
}

/// Runs `argv` plain in `container`, in the folder `cwd`, its input empty, to its end: what it
/// printed, or, when it failed, what it said.
pub fn plain(container: &Container, argv: &[&str], cwd: &str) -> Result<Vec<u8>, String> {
    plain_given(container, argv, cwd, (&Config::new(), &[]))
}

/// Runs `argv` plain in `container`, in the folder `cwd`, given `environment` and `input`, its
/// whole input, to its end: what it printed, or, when it failed, what it said. Neither goes on
/// its command line.
pub fn plain_given(
    container: &Container,
    argv: &[&str],
    cwd: &str,
    (environment, input): (&Config, &[u8]),
) -> Result<Vec<u8>, String> {
    let owned = owned(argv);
    let exec = Exec {
        argv: &owned,
        cwd,
        environment,
    };
    printed(container.run(&exec), input).map_err(|unprinted| match unprinted {
        Unprinted::Unrun(why) => why,
        Unprinted::Ended(ran) => {
            failed(argv.first().copied().unwrap_or_default(), ran.status, ran.output.as_bytes())
        }
    })
}

/// Runs `argv` plain in `container`, in the folder `cwd`, its input empty, to its end, each line
/// it says heard by `heard` as it says it: its exit status and what it printed, or why it
/// couldn't run.
pub fn plain_heard(
    container: &Container,
    argv: &[&str],
    cwd: &str,
    heard: &mut dyn FnMut(&str),
) -> Result<(i32, Vec<u8>), String> {
    let argv = owned(argv);
    let exec = Exec {
        argv: &argv,
        cwd,
        environment: &Config::new(),
    };
    let Run {
        stdin,
        stdout,
        stderr,
        process,
    } = container.run(&exec).map_err(|error| error.to_string())?;
    drop(stdin);
    let printed = std::thread::scope(|scope| {
        let printing = scope.spawn(move || {
            let mut bytes = Vec::new();
            let mut stdout = stdout;
            let _ = stdout.read_to_end(&mut bytes);
            bytes
        });
        let mut said = BufReader::new(stderr);
        let mut line = Vec::new();
        while said.read_until(b'\n', &mut line).is_ok_and(|read| read > 0) {
            heard(String::from_utf8_lossy(&line).trim_end());
            line.clear();
        }
        (printing.join()).unwrap_or_else(|panic| std::panic::resume_unwind(panic))
    });
    let status = process.wait().map_err(|error| error.to_string())?;
    Ok((status, printed))
}

/// Runs `argv` in a login shell in `container`, in the folder `cwd`, its input empty, to its end:
/// how it ended, and all it printed and said. What it starts and leaves running, a service of
/// `start`'s, runs on.
pub fn login(container: &Container, argv: &[&str], cwd: &str) -> Result<Ran, String> {
    let argv = owned(argv);
    let exec = Exec {
        argv: &argv,
        cwd,
        environment: &Config::new(),
    };
    let Run {
        stdin,
        stdout,
        stderr,
        process,
    } = container.run_script(&exec).map_err(|error| error.to_string())?;
    drop(stdin);
    let (printed, said) = both(stdout, stderr);
    let status = process.wait().map_err(|error| error.to_string())?;
    let mut all = printed;
    all.extend_from_slice(&said);
    Ok(Ran {
        status,
        output: tail(&all, OUTPUT),
    })
}

/// Runs `argv` in a login shell in `container`, in the folder `cwd`, its input empty, to its end,
/// each line it prints or says heard by `heard` as it comes: its exit status, or why it couldn't
/// run. What it starts and leaves running runs on.
pub fn login_heard(
    container: &Container,
    argv: &[&str],
    cwd: &str,
    heard: &mut dyn FnMut(&str),
) -> Result<i32, String> {
    let argv = owned(argv);
    let exec = Exec {
        argv: &argv,
        cwd,
        environment: &Config::new(),
    };
    let Run {
        stdin,
        stdout,
        stderr,
        process,
    } = container.run_script(&exec).map_err(|error| error.to_string())?;
    drop(stdin);
    let (said, lines) = crossbeam_channel::unbounded();
    std::thread::scope(|scope| {
        let printed = said.clone();
        scope.spawn(move || send_lines(stdout, &printed));
        scope.spawn(move || send_lines(stderr, &said));
        for line in lines {
            heard(String::from_utf8_lossy(&line).trim_end());
        }
    });
    process.wait().map_err(|error| error.to_string())
}

/// Sends each line `stream` gives to `lines`, until it ends or they're heard no more.
fn send_lines(stream: impl Read, lines: &Sender<Vec<u8>>) {
    let mut stream = BufReader::new(stream);
    loop {
        let mut line = Vec::new();
        match stream.read_until(b'\n', &mut line) {
            Ok(read) if read > 0 && lines.send(line).is_ok() => {}
            _ => return,
        }
    }
}

/// `run`, a program started, given `input`, its whole input, to its end: what it printed, or why
/// it printed nothing to go on.
fn printed(run: Result<Run, IncusError>, input: &[u8]) -> Result<Vec<u8>, Unprinted> {
    let Run {
        mut stdin,
        stdout,
        stderr,
        process,
    } = run.map_err(|error| Unprinted::Unrun(error.to_string()))?;
    let (printed, said) = std::thread::scope(|scope| {
        scope.spawn(move || {
            let _ = stdin.write_all(input);
        });
        both(stdout, stderr)
    });
    let status = process.wait().map_err(|error| Unprinted::Unrun(error.to_string()))?;
    if status == 0 {
        return Ok(printed);
    }
    let output = tail(&said, OUTPUT);
    Err(Unprinted::Ended(Ran { status, output }))
}

/// Why the program `program` failed, ending as `status` says after saying `said`: its last
/// words.
pub(crate) fn failed(program: &str, status: impl std::fmt::Display, said: &[u8]) -> String {
    let said = tail(said, TAIL);
    if said.is_empty() {
        format!("{program} exited with {status}")
    } else {
        format!("{program} exited with {status}: {said}")
    }
}

fn owned(argv: &[&str]) -> Vec<String> {
    argv.iter().map(|word| (*word).to_owned()).collect()
}

/// What `printed` and `said` give, each read to its end at once.
fn both(mut printed: impl Read + Send, mut said: impl Read + Send) -> (Vec<u8>, Vec<u8>) {
    std::thread::scope(|scope| {
        let saying = scope.spawn(move || {
            let mut bytes = Vec::new();
            let _ = said.read_to_end(&mut bytes);
            bytes
        });
        let mut bytes = Vec::new();
        let _ = printed.read_to_end(&mut bytes);
        let said = (saying.join()).unwrap_or_else(|panic| std::panic::resume_unwind(panic));
        (bytes, said)
    })
}

/// The last `most` of `bytes`, as text, trimmed.
pub(crate) fn tail(bytes: &[u8], most: usize) -> String {
    let start = bytes.len().saturating_sub(most);
    String::from_utf8_lossy(&bytes[start..]).trim().to_owned()
}
