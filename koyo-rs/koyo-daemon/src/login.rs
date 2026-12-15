//! The person's login environment, as `$SHELL -l -c 'env -0'` prints it (`docs/remote.md` 6.5):
//! what a terminal's program starts from, and where the harnesses keep their files
//! (`CLAUDE_CONFIG_DIR` and the like, often set in an rc file). A daemon a service manager starts
//! has a bare environment, and an app started from the Dock little more; the login shell has the
//! person's. A login shell, not an interactive one, whose rc files would print, prompt or hang:
//! as the agent host reads it (`koyo-agent-host/src/providers/shared/environment.ts`). The shell
//! is the user's (`user_shell`), started in the home folder, as a login starts one, so what its
//! rc files do there and the `PWD` it records are a person's shell's; it runs in a process group
//! of its own, which is killed if it takes longer than [`LOGIN_LIMIT`] or prints more than
//! [`OUTPUT_LIMIT`].

use std::ffi::OsString;
use std::io::{self, Read as _};
use std::os::unix::ffi::OsStringExt as _;
use std::os::unix::process::CommandExt as _;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::Duration;

/// How long the login shell may take to print its environment.
pub const LOGIN_LIMIT: Duration = Duration::from_secs(5);
/// The most a program asked here may print before it's taken as broken.
pub const OUTPUT_LIMIT: u64 = 4 << 20;

/// The login environment of the user this process runs as: their shell's (`SHELL`, else the
/// user database's, as [`crate::user_shell`] finds it), as [`environment`] reads it.
pub fn of_user() -> Result<Vec<(OsString, OsString)>, String> {
    let shell = crate::user_shell(std::env::var_os("SHELL"))
        .ok_or("no shell: SHELL is unset and the user database has none")?;
    environment(&shell)
}

/// The environment `shell` has as a login shell started in the home folder, each variable
/// `NAME=value`; an error says why it couldn't be read, as when it has no `PATH`.
pub fn environment(shell: &Path) -> Result<Vec<(OsString, OsString)>, String> {
    let home = crate::home_dir()
        .map_err(|refused| refused.to_string())?
        .ok_or("no home folder: HOME is unset and the user database has none")?;
    let mut command = Command::new(shell);
    command.args(["-l", "-c", "env -0"]).current_dir(home);
    let printed = output(command, LOGIN_LIMIT)
        .map_err(|error| format!("{} -l -c 'env -0': {error}", shell.display()))?;
    let environment = parse(&printed);
    if !environment.iter().any(|(name, _)| name == "PATH") {
        return Err(format!(
            "{}'s login environment has no PATH",
            shell.display()
        ));
    }
    Ok(environment)
}

/// The variables `env -0` printed: each `NAME=value`, ended by a NUL.
fn parse(printed: &[u8]) -> Vec<(OsString, OsString)> {
    (printed.split(|&byte| byte == 0))
        .filter_map(|entry| {
            let equals = entry.iter().position(|&byte| byte == b'=')?;
            (equals > 0).then(|| {
                (
                    OsString::from_vec(entry[..equals].to_vec()),
                    OsString::from_vec(entry[equals + 1..].to_vec()),
                )
            })
        })
        .collect()
}

/// What `command` prints on its output, given no input, within `limit`; it runs in a group of
/// its own, which is killed if it takes longer or prints more than [`OUTPUT_LIMIT`], and fails
/// if it ends with an error.
pub fn output(mut command: Command, limit: Duration) -> io::Result<Vec<u8>> {
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn()?;
    let pid = child.id();
    let Some(mut stdout) = child.stdout.take() else {
        return Err(io::Error::other("the program's output wasn't piped"));
    };
    let (tx, rx) = mpsc::sync_channel(1);
    std::thread::Builder::new()
        .name("login-output".into())
        .spawn(move || {
            let mut printed = Vec::new();
            let read = (&mut stdout)
                .take(OUTPUT_LIMIT + 1)
                .read_to_end(&mut printed);
            let _ = tx.send(read.map(|_| printed));
        })?;
    let Ok(printed) = rx.recv_timeout(limit) else {
        kill_group(pid);
        let _ = child.wait();
        return Err(io::Error::new(
            io::ErrorKind::TimedOut,
            format!("it took more than {}s", limit.as_secs()),
        ));
    };
    let printed = match printed {
        Ok(printed) if printed.len() as u64 <= OUTPUT_LIMIT => printed,
        unread => {
            kill_group(pid);
            let _ = child.wait();
            unread?;
            return Err(io::Error::other(format!(
                "it printed more than {OUTPUT_LIMIT} bytes"
            )));
        }
    };
    let status = child.wait()?;
    if !status.success() {
        return Err(io::Error::other(format!("it ended with {status}")));
    }
    Ok(printed)
}

/// Kills the process group `pid` leads, as a program started in a group of its own leads one.
pub fn kill_group(pid: u32) {
    // SAFETY: `killpg` takes two integers and touches no memory.
    unsafe { libc::killpg(pid as libc::pid_t, libc::SIGKILL) };
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    /// A shell for a test, at `name` under the target folder, that runs `script` whatever it's
    /// asked. A process of its own writes it beside its place and moves it there whole, so no
    /// test runs one still open for writing.
    fn stub_shell(name: &str, script: &str) -> PathBuf {
        let dir = Path::new(env!("KOYO_TARGET_DIR")).join("test-login-shells");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(name);
        let writes =
            r#"printf '#!/bin/sh\n%s\n' "$1" > "$2.$$" && chmod 755 "$2.$$" && mv "$2.$$" "$2""#;
        let written = Command::new("/bin/sh")
            .args(["-c", writes, "sh", script])
            .arg(&path)
            .status()
            .unwrap();
        assert!(written.success(), "{} wasn't written", path.display());
        path
    }

    #[test]
    fn env_dash_zero_reads_as_its_variables() {
        let parsed = parse(b"PATH=/a:/b\0EMPTY=\0MULTI=one\ntwo\0=nameless\0junk\0");
        let parsed: Vec<(String, String)> = (parsed.into_iter())
            .map(|(name, value)| (name.into_string().unwrap(), value.into_string().unwrap()))
            .collect();
        assert_eq!(
            parsed,
            [
                ("PATH".to_owned(), "/a:/b".to_owned()),
                ("EMPTY".to_owned(), String::new()),
                ("MULTI".to_owned(), "one\ntwo".to_owned()),
            ]
        );
    }

    #[test]
    fn a_login_environment_is_what_the_shell_prints_in_the_home_folder_and_one_without_a_path_or_in_time_is_an_error()
     {
        let printing = stub_shell(
            "printing",
            "printf 'PATH=/p\\0CLAUDE_CONFIG_DIR=/c\\0HERE=%s\\0' \"$(pwd -P)\"",
        );
        let read = environment(&printing).unwrap();
        assert_eq!(read[1], ("CLAUDE_CONFIG_DIR".into(), "/c".into()));
        let home = std::fs::canonicalize(dirs::home_dir().unwrap()).unwrap();
        assert_eq!(read[2], ("HERE".into(), home.into()), "it starts in the home folder");
        let pathless = stub_shell("pathless", "printf 'HOME=/h\\0'");
        let error = environment(&pathless).unwrap_err();
        assert!(error.contains("no PATH"), "{error}");
        let failing = stub_shell("failing", "exit 3");
        assert!(environment(&failing).is_err());
        let mut slow = Command::new("/bin/sh");
        slow.args(["-c", "sleep 30"]);
        let error = output(slow, Duration::from_millis(200)).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::TimedOut);
    }
}
