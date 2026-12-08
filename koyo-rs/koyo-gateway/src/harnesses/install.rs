//! Running a harness's own installer (`koyo_daemon::harnesses::Installer`), unattended, as the
//! person: in their login environment, in their home, with nothing to read on its input but the
//! script it runs, so it asks nothing. A script is fetched by `curl -fsSL` whole first, then run
//! by `bash -s`, as `curl | bash` runs it, so a failed fetch is said as one. Each program runs
//! in a process group of its own, killed if it takes longer than its limit; what it said last is
//! why it failed.

use std::ffi::OsString;
use std::io::{self, Read as _, Write as _};
use std::os::unix::process::CommandExt as _;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::Duration;

use koyo_daemon::harnesses::{Installer, on_path};
use koyo_daemon::login;

/// How long fetching an installer's script may take.
const FETCH_LIMIT: Duration = Duration::from_secs(120);
/// How long an installer may take, a harness's download on a slow line among it.
const INSTALL_LIMIT: Duration = Duration::from_mins(20);
/// The most of what an installer says that's kept to say why it failed.
const TAIL: usize = 4096;
/// The most of it a record says.
const SAID: usize = 300;

/// Runs `installer` as the login environment `login` has it, in `home`; why it failed, a
/// sentence.
pub fn run(installer: &Installer, login: &[(OsString, OsString)], home: &Path) -> Result<(), String> {
    match installer {
        Installer::Script { url, args } => {
            let curl = program("curl", login)?;
            let mut fetch = Command::new(curl);
            fetch.args(["-fsSL", url]);
            let script = login::output(placed(fetch, login, home), FETCH_LIMIT)
                .map_err(|error| format!("couldn't fetch {url}: {error}"))?;
            let mut bash = Command::new(program("bash", login)?);
            bash.arg("-s").args(args);
            said(placed(bash, login, home), Some(script), INSTALL_LIMIT)
                .map_err(|error| format!("{url} failed: {error}"))
        }
        Installer::Npm { package } => {
            let mut npm = Command::new(program("npm", login)?);
            npm.args(["install", "-g", package]);
            said(placed(npm, login, home), None, INSTALL_LIMIT)
                .map_err(|error| format!("npm install -g {package} failed: {error}"))
        }
    }
}

/// Where `name` is on the login `PATH`.
fn program(name: &str, login: &[(OsString, OsString)]) -> Result<std::path::PathBuf, String> {
    on_path(name, login).ok_or_else(|| format!("there's no {name} on the PATH"))
}

/// `command` in the login environment `login`, in `home`.
fn placed(mut command: Command, login: &[(OsString, OsString)], home: &Path) -> Command {
    command
        .env_clear()
        .envs(login.iter().map(|(name, value)| (name, value)))
        .current_dir(home);
    command
}

/// Runs `command`, given `input` on its input, or nothing, within `limit`, in a group of its own
/// that's killed if it takes longer; what it said last, its output and errors together, when it
/// ends with an error.
fn said(mut command: Command, input: Option<Vec<u8>>, limit: Duration) -> Result<(), String> {
    let (mut reading, writing) = io::pipe().map_err(|error| error.to_string())?;
    let errors = writing.try_clone().map_err(|error| error.to_string())?;
    command
        .stdin(if input.is_some() { Stdio::piped() } else { Stdio::null() })
        .stdout(writing)
        .stderr(errors)
        .process_group(0);
    let spawned = command.spawn();
    drop(command);
    let mut child = spawned.map_err(|error| error.to_string())?;
    let pid = child.id();
    if let (Some(input), Some(mut stdin)) = (input, child.stdin.take()) {
        let fed = std::thread::Builder::new()
            .name("gateway-installer-input".into())
            .spawn(move || {
                let _ = stdin.write_all(&input);
            });
        if let Err(error) = fed {
            login::kill_group(pid);
            let _ = child.wait();
            return Err(error.to_string());
        }
    }
    let (tx, rx) = mpsc::sync_channel(1);
    let read = std::thread::Builder::new()
        .name("gateway-installer-output".into())
        .spawn(move || {
            let mut tail = Vec::new();
            let mut chunk = [0; 4096];
            loop {
                match reading.read(&mut chunk) {
                    Ok(0) | Err(_) => break,
                    Ok(count) => {
                        tail.extend_from_slice(&chunk[..count]);
                        let over = tail.len().saturating_sub(TAIL);
                        tail.drain(..over);
                    }
                }
            }
            let _ = tx.send(tail);
        });
    if let Err(error) = read {
        login::kill_group(pid);
        let _ = child.wait();
        return Err(error.to_string());
    }
    let Ok(tail) = rx.recv_timeout(limit) else {
        login::kill_group(pid);
        let _ = child.wait();
        return Err(format!("it took more than {} minutes", limit.as_secs() / 60));
    };
    let status = child.wait().map_err(|error| error.to_string())?;
    if status.success() {
        return Ok(());
    }
    Err(match last_line(&tail) {
        Some(line) => format!("it ended with {status}: {line}"),
        None => format!("it ended with {status}"),
    })
}

/// The last line of `tail` with something on it, at most [`SAID`] bytes of it, with its
/// terminal's escapes, as a colored line has them, and other controls left out.
fn last_line(tail: &[u8]) -> Option<String> {
    let text = String::from_utf8_lossy(tail);
    let plain = (text.lines())
        .map(|line| plain(line).trim().to_owned())
        .rfind(|line| !line.is_empty())?;
    let mut end = plain.len().min(SAID);
    while !plain.is_char_boundary(end) {
        end -= 1;
    }
    Some(plain[..end].to_owned())
}

/// `line` without its escapes, `ESC [`, what they say, and the letter that ends them, nor any
/// other control.
fn plain(line: &str) -> String {
    let mut plain = String::with_capacity(line.len());
    let mut chars = line.chars().peekable();
    while let Some(char) = chars.next() {
        if char == '\u{1b}' && chars.next_if_eq(&'[').is_some() {
            while chars.next().is_some_and(|said| !('@'..='~').contains(&said)) {}
        } else if !char.is_control() {
            plain.push(char);
        }
    }
    plain
}

#[cfg(test)]
mod tests {
    use super::last_line;

    #[test]
    fn why_an_installer_failed_is_the_last_line_it_said_plain() {
        let said = b"Downloading...\n\x1b[31merror:\x1b[0m checksum mismatch\r\n\n  \n";
        assert_eq!(last_line(said).as_deref(), Some("error: checksum mismatch"));
        assert_eq!(last_line(b"\n \n"), None);
        let long = "\u{e9}".repeat(200);
        let cut = last_line(long.as_bytes()).unwrap();
        assert!(cut.len() <= 300 && cut.chars().all(|char| char == '\u{e9}'), "{cut}");
    }
}
