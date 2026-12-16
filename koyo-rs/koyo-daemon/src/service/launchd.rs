//! launchd's jobs: a property list each in `~/Library/LaunchAgents`, loaded into the domain of
//! the login at the screen, `gui/<uid>`, when there is one, else into the user's own,
//! `user/<uid>`, as a background job (`docs/remote.md` 8.5). Which of the two a job was loaded
//! into is its list's own `LimitLoadToSessionType`, `Aqua` or `Background`, and launchd loads
//! the list into that one again at the next login of its kind. A job at the screen reads the
//! Keychain and one loaded over SSH with nobody at the screen can't, so a Mac keeps one set,
//! the app's at the screen ([`take_over`]).

use std::ffi::OsStr;
use std::fs;
use std::io::{self, Cursor};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use plist::{Dictionary, Value};

use super::{Job, Manager, Standing, command};

/// launchd's command, and the words it takes before any.
#[cfg(target_os = "macos")]
pub(super) const COMMAND: (&str, &[&str]) = ("/bin/launchctl", &[]);

/// How long a job booted out may take to be gone: launchd's own wait before it kills one that
/// won't end (`ExitTimeOut`, 20 seconds), and five more for the kill.
const GONE_WAIT: Duration = Duration::from_secs(25);

/// `~/Library/LaunchAgents`.
#[cfg(target_os = "macos")]
pub(super) fn jobs_folder() -> io::Result<PathBuf> {
    let home = crate::home_dir()?
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "this user has no home folder"))?;
    Ok(home.join("Library").join("LaunchAgents"))
}

/// The session a job is limited to, which says the domain it's loaded into.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Session {
    /// The login at the screen's: `gui/<uid>`.
    Aqua,
    /// The user's own, there with nobody at the screen: `user/<uid>`.
    Background,
}

impl Session {
    fn name(self) -> &'static str {
        match self {
            Session::Aqua => "Aqua",
            Session::Background => "Background",
        }
    }

    fn named(name: &str) -> Option<Session> {
        [Session::Aqua, Session::Background]
            .into_iter()
            .find(|session| session.name() == name)
    }

    fn domain(self, user: u32) -> String {
        match self {
            Session::Aqua => format!("gui/{user}"),
            Session::Background => format!("user/{user}"),
        }
    }
}

/// Where the job `label`'s property list is.
pub(super) fn file(manager: &impl Manager, label: &str) -> PathBuf {
    manager.jobs().join(format!("{label}.plist"))
}

/// The property list of `job`, limited to `session`.
fn property_list(job: &Job, session: Session) -> io::Result<Vec<u8>> {
    let mut list = Dictionary::new();
    list.insert("Label".into(), job.label.clone().into());
    let command = job.command.iter().cloned().map(Value::String).collect();
    list.insert("ProgramArguments".into(), Value::Array(command));
    list.insert("WorkingDirectory".into(), job.folder.clone().into());
    let environment = (job.environment.iter())
        .map(|(name, value)| (name.clone(), Value::String(value.clone())))
        .collect();
    list.insert(
        "EnvironmentVariables".into(),
        Value::Dictionary(environment),
    );
    list.insert("StandardErrorPath".into(), job.log.clone().into());
    list.insert("RunAtLoad".into(), true.into());
    list.insert("KeepAlive".into(), true.into());
    list.insert("ProcessType".into(), "Interactive".into());
    list.insert("LimitLoadToSessionType".into(), session.name().into());
    let mut bytes = Vec::new();
    (Value::Dictionary(list).to_writer_xml(&mut bytes)).map_err(io::Error::other)?;
    Ok(bytes)
}

/// The session the list at `file` limits its job to; `None` when there's no list.
fn recorded(file: &Path) -> io::Result<Option<Session>> {
    let bytes = match fs::read(file) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    let list = Value::from_reader(Cursor::new(bytes)).map_err(io::Error::other)?;
    let session = (list.as_dictionary())
        .and_then(|list| list.get("LimitLoadToSessionType"))
        .and_then(Value::as_string)
        .and_then(Session::named);
    session.map(Some).ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!("{} has no session type Koyo writes", file.display()),
        )
    })
}

/// Whether `target`, a domain or a job in one, is there: launchd prints only one that is.
fn there(manager: &impl Manager, target: &str) -> io::Result<bool> {
    Ok(manager
        .run(&[OsStr::new("print"), OsStr::new(target)])?
        .succeeded())
}

/// The session a job registered now is limited to: the screen's, while someone is logged in
/// there, else the user's own.
fn session_now(manager: &impl Manager) -> io::Result<Session> {
    let screen = there(manager, &Session::Aqua.domain(manager.user()))?;
    Ok(if screen {
        Session::Aqua
    } else {
        Session::Background
    })
}

/// Boots the job `label` out of `domain`, and returns once launchd has let it go, its daemon
/// ended: `bootout` returns before. Nothing loaded there is nothing to do.
fn boot_out(manager: &impl Manager, domain: &str, label: &str) -> io::Result<()> {
    let target = format!("{domain}/{label}");
    if !there(manager, &target)? {
        return Ok(());
    }
    command(manager, &[OsStr::new("bootout"), OsStr::new(&target)])?;
    let until = Instant::now() + GONE_WAIT;
    while there(manager, &target)? {
        if Instant::now() >= until {
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                format!("launchd didn't let go of {target}"),
            ));
        }
        std::thread::park_timeout(Duration::from_millis(100));
    }
    Ok(())
}

/// Loads the list at `file` into `domain`, which runs its job.
fn bootstrap(manager: &impl Manager, domain: &str, file: &Path) -> io::Result<()> {
    let args = [
        OsStr::new("bootstrap"),
        OsStr::new(domain),
        file.as_os_str(),
    ];
    command(manager, &args)
}

/// Writes `job`'s list for the session of now and loads it into that session's domain, which
/// runs it. One loaded already, in either domain, is booted out first.
pub(super) fn register(job: &Job, manager: &impl Manager) -> io::Result<()> {
    let session = session_now(manager)?;
    let file = file(manager, &job.label);
    if let Some(before) = recorded(&file)? {
        boot_out(manager, &before.domain(manager.user()), &job.label)?;
    }
    fs::create_dir_all(manager.jobs())?;
    fs::write(&file, property_list(job, session)?)?;
    bootstrap(manager, &session.domain(manager.user()), &file)
}

/// How `job` stands with `manager`: its list missing, another one, or its own in the session the
/// list names.
pub(super) fn standing(job: &Job, manager: &impl Manager) -> io::Result<Standing> {
    let file = file(manager, &job.label);
    let Some(session) = recorded(&file)? else {
        return Ok(Standing::Unregistered);
    };
    if fs::read(&file)? == property_list(job, session)? {
        Ok(Standing::Current)
    } else {
        Ok(Standing::Stale)
    }
}

/// Boots the job `label` out of the domain its list names and deletes the list.
pub(super) fn unregister(label: &str, manager: &impl Manager) -> io::Result<()> {
    let file = file(manager, label);
    let Some(session) = recorded(&file)? else {
        return Ok(());
    };
    boot_out(manager, &session.domain(manager.user()), label)?;
    fs::remove_file(&file)
}

/// Deletes the job `label`'s list, whose daemon asks, then boots the job out of the domain the
/// list named. A job loaded nowhere has its list deleted alone. launchd has no boot-out that
/// answers first: it ends the job's processes, `launchctl` among them, as it is asked, so the
/// boot-out ends the daemon that asks.
pub(super) fn unregister_own(label: &str, manager: &impl Manager) -> io::Result<()> {
    let file = file(manager, label);
    let Some(session) = recorded(&file)? else {
        return Ok(());
    };
    fs::remove_file(&file)?;
    let target = format!("{}/{label}", session.domain(manager.user()));
    if !there(manager, &target)? {
        return Ok(());
    }
    command(manager, &[OsStr::new("bootout"), OsStr::new(&target)])
}

/// Has launchd run the job `label`, running already or not: a job loaded already runs as launchd
/// read its list as it loaded it. A job whose list is there but that isn't loaded, as one of the
/// user's own domain may not be after the Mac restarts (`docs/remote.md` 8.5), is loaded instead,
/// which runs it.
pub(super) fn start(label: &str, manager: &impl Manager) -> io::Result<()> {
    let target = target_of(label, manager)?;
    if !there(manager, &target)? {
        let file = file(manager, label);
        let session = recorded(&file)?.ok_or_else(|| unregistered(label))?;
        return bootstrap(manager, &session.domain(manager.user()), &file);
    }
    command(manager, &[OsStr::new("kickstart"), OsStr::new(&target)])
}

/// Has launchd end the job `label`'s daemon and run it again as its list says now: loaded again,
/// which returns once the one running has ended and the next has started.
pub(super) fn restart(label: &str, manager: &impl Manager) -> io::Result<()> {
    reload(label, manager)
}

/// Has launchd restart the job `label` from inside its daemon: `kickstart -k`, which ends the
/// daemon that asks and runs the job again once it has ended, and answers only then, so the
/// daemon ends as it asks. A boot-out would end the daemon before it could load the job again.
pub(super) fn restart_own(label: &str, manager: &impl Manager) -> io::Result<()> {
    let target = target_of(label, manager)?;
    let args = [OsStr::new("kickstart"), OsStr::new("-k"), OsStr::new(&target)];
    command(manager, &args)
}

/// Writes `job`'s list over the one registered, in the session that list names, which another
/// program or release wrote: launchd reads it as the job is next loaded, which each restart is;
/// neither starts nor stops the daemon.
pub(super) fn rewrite(job: &Job, manager: &impl Manager) -> io::Result<()> {
    let file = file(manager, &job.label);
    let session = recorded(&file)?.ok_or_else(|| unregistered(&job.label))?;
    fs::write(&file, property_list(job, session)?)
}

/// Boots the job `label` out of the domain its list names, unless it's loaded nowhere, and loads
/// its list there, which runs it as the list says now. A job of the user's own domain may be loaded nowhere after the
/// Mac restarts (`docs/remote.md` 8.5).
fn reload(label: &str, manager: &impl Manager) -> io::Result<()> {
    let file = file(manager, label);
    let session = recorded(&file)?.ok_or_else(|| unregistered(label))?;
    let domain = session.domain(manager.user());
    boot_out(manager, &domain, label)?;
    bootstrap(manager, &domain, &file)
}

/// The job `label` in the domain its list names.
fn target_of(label: &str, manager: &impl Manager) -> io::Result<String> {
    let session = recorded(&file(manager, label))?.ok_or_else(|| unregistered(label))?;
    Ok(format!("{}/{label}", session.domain(manager.user())))
}

/// That no job `label` is registered.
fn unregistered(label: &str) -> io::Error {
    io::Error::new(
        io::ErrorKind::NotFound,
        format!("no job {label} is registered"),
    )
}

/// Whether the job `label` is loaded into the user's own domain, as one loaded over SSH with
/// nobody at the screen is (`docs/remote.md` 8.5): after the Mac restarts it runs only once
/// someone logs in over SSH. False for one at the screen's login, or none registered.
pub(super) fn in_background(label: &str, manager: &impl Manager) -> io::Result<bool> {
    Ok(recorded(&file(manager, label))? == Some(Session::Background))
}

/// Those of `jobs` loaded over SSH with nobody at the screen, into the user's own domain, while
/// someone is at the screen now: the ones [`take_over`] moves. None while nobody is.
pub fn loaded_over_ssh<'a>(jobs: &'a [Job], manager: &impl Manager) -> io::Result<Vec<&'a Job>> {
    if session_now(manager)? == Session::Background {
        return Ok(Vec::new());
    }
    let mut over_ssh = Vec::new();
    for job in jobs {
        if recorded(&file(manager, &job.label))? == Some(Session::Background) {
            over_ssh.push(job);
        }
    }
    Ok(over_ssh)
}

/// Keeps a Mac to one set of jobs, the app's at the screen (`docs/remote.md` 7.4): each of the
/// app's `jobs` [`loaded_over_ssh`] is booted out of the user's own domain, written as `jobs`
/// says and loaded into the screen's, where it reads the Keychain. Its daemon restarts, and
/// what it runs ends with it, so the app asks first while terminals run.
pub fn take_over(jobs: &[Job], manager: &impl Manager) -> io::Result<()> {
    for job in loaded_over_ssh(jobs, manager)? {
        register(job, manager)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests;
