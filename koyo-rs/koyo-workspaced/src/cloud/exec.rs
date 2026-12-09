//! Running a program in a container of Koyo's, as `koyo` (`docs/cloud.md` 3.3): Koyo's own
//! work, run plain and waited on ([`plain`]); the person's scripts, `install` and `start`, run in
//! a login shell, which loads the project's environment, and waited on, what they leave running
//! running on ([`login`]); a container of either of Koyo's projects reached by its name, and
//! started for Koyo's execs ([`boot`]).

use std::io::{Read, Write as _};
use std::path::Path;

use koyo_incus::{Client, StateChange};
use koyo_place::{Config, Container, Exec, Layout, Place, Places, Run};

/// The most of what a program said that a failure keeps.
const TAIL: usize = 2000;
/// The most of what a script printed and said that its failure keeps: its last 64 KiB.
const OUTPUT: usize = 64 * 1024;

/// How a script ended: its exit status, and the end of what it printed, then what it said.
pub struct Ran {
    pub status: i32,
    pub output: String,
}

/// Starts the container `name` of the project `client` speaks for, laid out as `layout` says,
/// and readies it for Koyo's execs: the folder their files go in, made now it runs
/// (`docs/cloud.md` 3.3).
pub fn boot(client: &Client, layout: &Layout, name: &str) -> Result<Container, String> {
    client.change_state(name, StateChange::Start).map_err(|error| error.to_string())?;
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
    let argv: Vec<String> = argv.iter().map(|word| (*word).to_owned()).collect();
    let exec = Exec {
        argv: &argv,
        cwd,
        environment,
    };
    let Run {
        mut stdin,
        stdout,
        stderr,
        process,
    } = container.run(&exec).map_err(|error| error.to_string())?;
    let (printed, said) = std::thread::scope(|scope| {
        scope.spawn(move || {
            let _ = stdin.write_all(input);
        });
        both(stdout, stderr)
    });
    let status = process.wait().map_err(|error| error.to_string())?;
    if status == 0 {
        return Ok(printed);
    }
    let said = tail(&said, TAIL);
    let program = argv.first().map_or("", String::as_str);
    Err(if said.is_empty() {
        format!("{program} exited with {status}")
    } else {
        format!("{program} exited with {status}: {said}")
    })
}

/// Runs `script` with bash in a login shell in `container`, in the folder `cwd`, its input
/// empty, to its end: what it starts and leaves running, a service of `start`'s, runs on.
pub fn login(container: &Container, script: &str, cwd: &str) -> Result<Ran, String> {
    let argv = ["bash".to_owned(), "-c".to_owned(), script.to_owned()];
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
fn tail(bytes: &[u8], most: usize) -> String {
    let start = bytes.len().saturating_sub(most);
    String::from_utf8_lossy(&bytes[start..]).trim().to_owned()
}
