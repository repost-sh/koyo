//! systemd's user units: `~/.config/systemd/user/<label>.service` each, enabled so the user's
//! manager starts it with the user's session, or at boot once lingering is on
//! (`docs/remote.md` 8.4), and restarts it whenever it ends. Built for Linux. On a Mac, where it
//! can't run, its unit and its command lines are tested against a fake manager.

use std::ffi::OsStr;
use std::fmt::Write as _;
use std::fs;
use std::io;
use std::path::PathBuf;

use super::{Job, Manager, Standing, command};
use crate::user_name;

/// systemd's command, and the words it takes before any: the user's manager, not the system's.
#[cfg(target_os = "linux")]
pub(super) const COMMAND: (&str, &[&str]) = ("systemctl", &["--user"]);

/// `$XDG_CONFIG_HOME/systemd/user`, `~/.config/systemd/user` by default.
#[cfg(target_os = "linux")]
pub(super) fn jobs_folder() -> io::Result<PathBuf> {
    let config = crate::user_dir(dirs::config_dir)?
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "this user has no config folder"))?;
    Ok(config.join("systemd").join("user"))
}

/// The unit the job `label` is.
fn unit_name(label: &str) -> String {
    format!("{label}.service")
}

/// Where the job `label`'s unit is.
pub(super) fn file(manager: &impl Manager, label: &str) -> PathBuf {
    manager.jobs().join(unit_name(label))
}

/// The unit of `job`: one after other jobs wants them and is ordered after them, and one whose
/// daemon says when it's ready is of the type that waits for it (`notify`).
fn unit(job: &Job) -> String {
    let command: Vec<_> = job.command.iter().map(|word| quoted(word, true)).collect();
    let mut unit = String::new();
    if !job.after.is_empty() {
        let after: Vec<String> = job.after.iter().map(|label| unit_name(label)).collect();
        let after = after.join(" ");
        let _ = write!(unit, "[Unit]\nWants={after}\nAfter={after}\n\n");
    }
    unit.push_str("[Service]\n");
    if job.notifies {
        unit.push_str("Type=notify\n");
    }
    let _ = writeln!(unit, "ExecStart={}", command.join(" "));
    let _ = writeln!(unit, "WorkingDirectory={}", job.folder.replace('%', "%%"));
    for (name, value) in &job.environment {
        let _ = writeln!(
            unit,
            "Environment={}",
            quoted(&format!("{name}={value}"), false)
        );
    }
    let _ = writeln!(unit, "StandardError=append:{}", job.log.replace('%', "%%"));
    unit.push_str("Restart=always\n\n[Install]\nWantedBy=default.target\n");
    unit
}

/// `word` in double quotes, as a unit takes a word of a command line or an assignment: a
/// backslash and a quote escaped, `%` doubled, which would start a specifier, and in a command
/// line `$` too, which would start a variable.
fn quoted(word: &str, command_line: bool) -> String {
    let mut quoted = String::from("\"");
    for character in word.chars() {
        match character {
            '\\' => quoted.push_str("\\\\"),
            '"' => quoted.push_str("\\\""),
            '%' => quoted.push_str("%%"),
            '$' if command_line => quoted.push_str("$$"),
            other => quoted.push(other),
        }
    }
    quoted.push('"');
    quoted
}

/// Writes `job`'s unit, enables it, and restarts it, which starts one not running and has one
/// that is run as the unit now says.
pub(super) fn register(job: &Job, manager: &impl Manager) -> io::Result<()> {
    fs::create_dir_all(manager.jobs())?;
    fs::write(file(manager, &job.label), unit(job))?;
    let name = unit_name(&job.label);
    command(manager, &[OsStr::new("daemon-reload")])?;
    command(manager, &[OsStr::new("enable"), OsStr::new(&name)])?;
    command(manager, &[OsStr::new("restart"), OsStr::new(&name)])
}

/// How `job` stands with `manager`: its unit missing, another one, or its own.
pub(super) fn standing(job: &Job, manager: &impl Manager) -> io::Result<Standing> {
    match fs::read_to_string(file(manager, &job.label)) {
        Ok(written) if written == unit(job) => Ok(Standing::Current),
        Ok(_) => Ok(Standing::Stale),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Standing::Unregistered),
        Err(error) => Err(error),
    }
}

/// Writes `job`'s unit over the one there and has the manager read its units again, which
/// neither starts nor stops its daemon: it runs as the unit says from its next start.
pub(super) fn rewrite(job: &Job, manager: &impl Manager) -> io::Result<()> {
    fs::write(file(manager, &job.label), unit(job))?;
    command(manager, &[OsStr::new("daemon-reload")])
}

/// Disables and stops the unit of the job `label`, which returns once its daemon has ended, and
/// deletes it.
pub(super) fn unregister(label: &str, manager: &impl Manager) -> io::Result<()> {
    let file = file(manager, label);
    if !file.try_exists()? {
        return Ok(());
    }
    let name = unit_name(label);
    command(
        manager,
        &[
            OsStr::new("disable"),
            OsStr::new("--now"),
            OsStr::new(&name),
        ],
    )?;
    fs::remove_file(&file)?;
    command(manager, &[OsStr::new("daemon-reload")])
}

/// Disables the unit of the job `label`, whose daemon asks, deletes it and has the manager
/// forget it, then asks the stop that ends the daemon. A unit loaded but deleted stays
/// stoppable. The stop is asked without waiting for it (`--no-block`): it ends every process of
/// the unit, `systemctl` among them were it waiting, so the daemon would hear it failed.
pub(super) fn unregister_own(label: &str, manager: &impl Manager) -> io::Result<()> {
    let file = file(manager, label);
    if !file.try_exists()? {
        return Ok(());
    }
    let name = unit_name(label);
    command(manager, &[OsStr::new("disable"), OsStr::new(&name)])?;
    fs::remove_file(&file)?;
    command(manager, &[OsStr::new("daemon-reload")])?;
    command(
        manager,
        &[OsStr::new(NO_BLOCK), OsStr::new("stop"), OsStr::new(&name)],
    )
}

/// Restarts the unit of the job `label` from inside its daemon, asked without waiting
/// (`--no-block`), as its stop is in [`unregister_own`].
pub(super) fn restart_own(label: &str, manager: &impl Manager) -> io::Result<()> {
    command(
        manager,
        &[
            OsStr::new(NO_BLOCK),
            OsStr::new("restart"),
            OsStr::new(&unit_name(label)),
        ],
    )
}

/// `systemctl`'s word for a job enqueued and not waited for.
const NO_BLOCK: &str = "--no-block";

/// Starts the unit of the job `label`, running already or not.
pub(super) fn start(label: &str, manager: &impl Manager) -> io::Result<()> {
    command(
        manager,
        &[OsStr::new("start"), OsStr::new(&unit_name(label))],
    )
}

/// Restarts the unit of the job `label`: `restart` returns once the daemon running has ended
/// and the next has started.
pub(super) fn restart(label: &str, manager: &impl Manager) -> io::Result<()> {
    command(
        manager,
        &[OsStr::new("restart"), OsStr::new(&unit_name(label))],
    )
}

/// Makes sure this user lingers: logind is asked whether they do, and, when they don't, to let
/// them without asking for a password (`--no-ask-password`), which it does where its policy lets
/// a user linger for themself (`docs/remote.md` 8.4). Where it won't, only an administrator can,
/// and this user is named for them.
pub(super) fn linger(manager: &impl Manager) -> io::Result<Option<String>> {
    let user = manager.user().to_string();
    let state = manager.logins(&[
        OsStr::new("show-user"),
        OsStr::new(&user),
        OsStr::new("--property=Linger"),
        OsStr::new("--value"),
    ])?;
    if state.succeeded() && state.out == "yes" {
        return Ok(None);
    }
    let enabled = manager.logins(&[OsStr::new("--no-ask-password"), OsStr::new("enable-linger")])?;
    if enabled.succeeded() {
        return Ok(None);
    }
    let user = user_name().ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::NotFound,
            format!("user {user} has no name in the user database"),
        )
    })?;
    Ok(Some(user))
}

#[cfg(test)]
mod tests;
