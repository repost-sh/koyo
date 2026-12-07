//! A daemon's launchd job on this Mac, for real (`docs/remote.md` 7.4): registered for a scratch
//! data folder, so under a label of its own, it runs the workspace service's binary, which
//! `script/cargo build -p koyo-workspaced` builds into `target/debug` first. Ignored, as it loads
//! a job into this user's launchd; run it with
//! `script/cargo test -p koyo-daemon --test launchd -- --ignored --nocapture`. Its job is
//! unregistered however the test ends.

#![cfg(target_os = "macos")]

use std::io;
use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

use koyo_daemon::service::{self, Job, Manager as _, System};
use koyo_daemon::{DaemonDir, connect};

/// Unregisters the job of the daemon in `dir` once dropped, so a test that failed leaves no job
/// behind; one that passed unregistered it itself, and saw that it did.
struct Registered<'a> {
    dir: &'a DaemonDir,
    system: &'a System,
}

impl Drop for Registered<'_> {
    fn drop(&mut self) {
        let _ = service::unregister(self.dir, self.system);
    }
}

/// The pid the daemon in `dir` wrote into its lock.
fn pid(dir: &DaemonDir) -> Option<libc::pid_t> {
    std::fs::read_to_string(dir.lock())
        .ok()?
        .trim()
        .parse()
        .ok()
}

/// Whether `ready` holds within `wait`.
fn within(wait: Duration, ready: impl Fn() -> bool) -> bool {
    let until = Instant::now() + wait;
    while !ready() {
        if Instant::now() >= until {
            return false;
        }
        std::thread::park_timeout(Duration::from_millis(100));
    }
    true
}

/// What `launchctl print` says of `target`: its exit code and its first line.
fn print(target: &str) -> io::Result<(Option<i32>, String)> {
    let printed = Command::new("/bin/launchctl")
        .args(["print", target])
        .output()?;
    let said = [printed.stdout, printed.stderr].concat();
    let said = String::from_utf8_lossy(&said);
    let first = said.lines().next().unwrap_or_default().to_owned();
    Ok((printed.status.code(), first))
}

#[test]
#[ignore = "Loads a job into this user's launchd and needs koyo-workspaced built; see the module docs"]
fn launchd_keeps_a_registered_daemon_running_until_it_is_unregistered() {
    let target_dir = Path::new(env!("KOYO_TARGET_DIR"));
    let root = (target_dir.join("test-paths")).join(format!("launchd-{}", std::process::id()));
    let (data, home) = (root.join("data"), root.join("home"));
    std::fs::create_dir_all(&home).unwrap();
    let dir = DaemonDir::new(data.join("workspace"), "workspace");
    let program = target_dir.join("debug").join("koyo-workspaced");
    assert!(program.exists(), "build {} first", program.display());
    let environment = [
        ("KOYO_DATA_DIR", data.as_os_str()),
        ("HOME", home.as_os_str()),
    ];
    let job = Job::of(&dir, &program, &[], &environment).unwrap();
    let label = job.label().to_owned();
    println!("label: {label}");
    let system = System::of_this_user().unwrap();
    let file = system.jobs().join(format!("{label}.plist"));

    let registered = Registered {
        dir: &dir,
        system: &system,
    };
    job.register(&system).unwrap();
    assert!(service::registered(&dir, &system).unwrap());
    println!("registered: {}", file.display());
    let loaded = format!("gui/{}/{label}", system.user());
    println!("launchctl print {loaded}: {:?}", print(&loaded).unwrap());
    service::start(&dir, &system).unwrap();
    let first = pid(&dir).unwrap();
    println!("listening on {}, pid {first}", dir.socket().display());

    // SAFETY: `kill` takes a pid and a signal number, and borrows nothing; the pid is that of
    // the daemon this test's job runs, which holds its lock.
    assert_eq!(unsafe { libc::kill(first, libc::SIGKILL) }, 0);
    let killed = Instant::now();
    println!("killed {first}");
    let back = || pid(&dir).is_some_and(|pid| pid != first) && connect(&dir.socket()).is_ok();
    assert!(
        within(Duration::from_secs(20), back),
        "launchd didn't bring it back"
    );
    let second = pid(&dir).unwrap();
    println!(
        "launchd brought it back as {second} after {:?}",
        killed.elapsed()
    );

    service::unregister(&dir, &system).unwrap();
    drop(registered);
    println!("unregistered");
    assert!(!file.exists(), "its list is gone");
    assert!(!service::registered(&dir, &system).unwrap());
    for domain in ["gui", "user"] {
        let target = format!("{domain}/{}/{label}", system.user());
        let (code, said) = print(&target).unwrap();
        println!("launchctl print {target}: {code:?} {said}");
        assert_eq!(code, Some(113), "launchd still has {target}");
    }
    assert!(connect(&dir.socket()).is_err(), "nothing listens");
    // SAFETY: as above; signal 0 only asks whether the process is there.
    let there = unsafe { libc::kill(second, 0) } == 0;
    println!("pid {second} still there: {there}");
    assert!(!there);
    std::fs::remove_dir_all(&root).unwrap();
}
