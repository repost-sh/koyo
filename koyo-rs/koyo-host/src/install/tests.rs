use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use super::*;

#[path = "../../tests/support/program.rs"]
mod program;
#[path = "../../tests/support/scratch.rs"]
pub(super) mod scratch;

use scratch::scratch;

/// Unpacks `version` into `root` as an update does: its programs, each a script that says
/// `koyo`'s usage, `agent_says` for the agent host's, or a Node's version for the Editor's
/// server, written as `program::write` writes one.
fn unpack(root: &Root, version: &str, agent_says: &str) -> PathBuf {
    let folder = root.partial(version);
    for (name, says) in [
        ("koyo", "usage: koyo <termd | remote> [ARG...]"),
        ("koyo-agent-host", agent_says),
    ] {
        program::write(
            &folder.join(name),
            &format!("#!/bin/sh\necho '{says}' >&2\nexit 2\n"),
        );
    }
    program::write(&folder.join("editor-server/lib/node"), "#!/bin/sh\necho v22.20.0\n");
    folder
}

const AGENT_USAGE: &str = "2026-12-06T20:01:03Z ERROR usage: koyo-agent-host --dir <folder>";

#[test]
fn a_version_runs_through_current() {
    let path = scratch("install-current");
    let root = Root::at(&path);
    let version = root.version("0.2.0");
    fs::create_dir_all(&version).unwrap();
    fs::write(version.join("koyo"), "").unwrap();
    std::os::unix::fs::symlink(Path::new(VERSIONS).join("0.2.0"), root.current()).unwrap();
    let running = fs::canonicalize(root.current().join("koyo")).unwrap();
    assert_eq!(
        running,
        version.join("koyo"),
        "the link resolves to the version"
    );
    assert_eq!(linked(running), path.join("current/koyo"));
    assert_eq!(
        linked(version.join("koyo-agent-host")),
        path.join("current/koyo-agent-host"),
        "one rule for both programs"
    );
    assert_eq!(
        root.running(Blocking::lent()).unwrap().as_deref(),
        Some("0.2.0")
    );
    fs::remove_dir_all(&path).unwrap();
}

#[test]
fn a_program_outside_the_versions_keeps_its_own_path() {
    for path in [
        "/home/ana/koyo/target/debug/koyo-host",
        "/home/ana/.local/share/koyo/current/koyo",
        "/opt/0.2.0/koyo",
        "/koyo",
    ] {
        assert_eq!(linked(PathBuf::from(path)), PathBuf::from(path), "{path}");
    }
}

#[test]
fn an_install_marks_the_version_complete_and_flips_current_and_again_does_nothing_more() {
    let path = scratch("install-flip");
    let root = Root::at(&path);
    let may = Blocking::lent();
    assert_eq!(root.running(may).unwrap(), None);
    unpack(&root, "0.2.0", AGENT_USAGE);

    assert_eq!(install(&root, "0.2.0", may), Ok(()));
    assert!(
        !root.partial("0.2.0").exists(),
        "the partial folder is renamed"
    );
    assert!(root.version("0.2.0").join("koyo").is_file());
    assert_eq!(
        fs::read_link(root.current()).unwrap(),
        Path::new("versions/0.2.0")
    );

    assert_eq!(
        install(&root, "0.2.0", may),
        Ok(()),
        "run again from the complete folder"
    );
    unpack(&root, "0.2.0", AGENT_USAGE);
    assert_eq!(
        install(&root, "0.2.0", may),
        Ok(()),
        "a second unpack of a complete one"
    );
    assert!(
        !root.partial("0.2.0").exists(),
        "the complete one stays, the unpack goes"
    );

    unpack(&root, "0.3.0", AGENT_USAGE);
    assert_eq!(install(&root, "0.3.0", may), Ok(()));
    assert_eq!(root.running(may).unwrap().as_deref(), Some("0.3.0"));
    assert!(root.version("0.2.0").is_dir(), "the version before stays");
    let names: Vec<String> = (fs::read_dir(&path).unwrap())
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(
        names.len(),
        2,
        "nothing left beside the link and the versions: {names:?}"
    );
    fs::remove_dir_all(&path).unwrap();
}

#[test]
fn a_version_whose_agent_host_doesnt_run_here_isnt_put_in_place() {
    let path = scratch("install-broken");
    let root = Root::at(&path);
    let may = Blocking::lent();
    unpack(&root, "0.2.0", AGENT_USAGE);
    install(&root, "0.2.0", may).unwrap();
    unpack(
        &root,
        "0.3.0",
        "cannot execute binary file: Exec format error",
    );

    let refused = install(&root, "0.3.0", may).unwrap_err();
    assert_eq!(
        refused,
        "Koyo 0.3.0 doesn't run here: koyo-agent-host answered \"cannot execute binary file: \
         Exec format error\", not its usage."
    );
    assert!(root.partial("0.3.0").is_dir(), "not marked complete");
    assert!(!root.version("0.3.0").exists());
    assert_eq!(root.running(may).unwrap().as_deref(), Some("0.2.0"));

    root.remove_partials(may).unwrap();
    assert!(!root.partial("0.3.0").exists());
    assert!(
        root.version("0.2.0").is_dir(),
        "a complete version isn't a partial one"
    );
    assert_eq!(
        install(&root, "0.4.0", may).unwrap_err(),
        format!(
            "Koyo 0.4.0 isn't unpacked in {}.",
            root.versions().display()
        )
    );
    fs::remove_dir_all(&path).unwrap();
}

#[test]
fn current_names_a_whole_version_at_every_instant_of_a_flip() {
    let path = scratch("install-atomic");
    let root = Root::at(&path);
    let may = Blocking::lent();
    for version in ["1.0.0", "2.0.0"] {
        unpack(&root, version, AGENT_USAGE);
        install(&root, version, may).unwrap();
    }
    let done = Arc::new(AtomicBool::new(false));
    let reading = {
        let (done, program) = (Arc::clone(&done), root.current().join("koyo"));
        std::thread::spawn(move || {
            let mut reads = 0_u32;
            while !done.load(Ordering::Relaxed) || reads == 0 {
                assert!(
                    program.is_file(),
                    "current named no version on read {reads}"
                );
                reads += 1;
            }
            reads
        })
    };
    for flip in 0..400 {
        let version = if flip % 2 == 0 { "1.0.0" } else { "2.0.0" };
        assert_eq!(install(&root, version, may), Ok(()));
    }
    done.store(true, Ordering::Relaxed);
    assert!(reading.join().unwrap() > 0);
    fs::remove_dir_all(&path).unwrap();
}

/// An update writes again each daemon's job registered as another release wrote it, the daemons
/// left to its restart, and leaves the job written as this release writes it and the one not
/// registered alone.
#[cfg(target_os = "linux")]
#[test]
fn an_update_writes_again_the_jobs_another_release_wrote_and_leaves_the_rest() {
    use koyo_daemon::service::Standing;
    use koyo_daemon::service::fake::Fake;
    use koyo_gateway_control::update::Daemon as Kept;

    use crate::daemons::{All, Machine};

    let root = scratch("rewrite-stale");
    let koyo = Path::new("/opt/koyo/current/koyo");
    let host = Path::new("/opt/koyo/current/koyo-agent-host");
    let site = koyo_place::Site::server();
    let all = All::run_by(&root.join("d"), koyo, host, &site, Machine::THIS).unwrap();
    let manager = Fake::new(root.join("jobs"), root.join("loaded"), false);
    let terminal = all.job(Kept::Terminals).unwrap();
    let workspace = all.job(Kept::Workspace).unwrap();
    terminal.register(&manager).unwrap();
    workspace.register(&manager).unwrap();
    let unit = root.join("jobs").join(format!("{}.service", terminal.label()));
    let before = fs::read_to_string(&unit).unwrap().replace("Type=notify\n", "");
    fs::write(&unit, before).unwrap();
    manager.ran();

    all.rewrite_stale(&manager, Blocking::lent()).unwrap();
    assert_eq!(manager.ran(), ["daemon-reload".to_owned()], "written, no daemon restarted");
    for daemon in [Kept::Terminals, Kept::Workspace] {
        assert_eq!(all.job(daemon).unwrap().standing(&manager).unwrap(), Standing::Current);
    }
    let chats = all.job(Kept::Chats).unwrap();
    assert_eq!(chats.standing(&manager).unwrap(), Standing::Unregistered);
    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn a_second_build_of_a_release_is_installed_beside_the_first_and_runs() {
    let path = scratch("install-builds");
    let root = Root::at(&path);
    let may = Blocking::lent();
    let first = folder("0.3.0", &"1".repeat(40));
    let second = folder("0.3.0", &"2".repeat(40));
    unpack(&root, &first, AGENT_USAGE);
    assert_eq!(install(&root, &first, may), Ok(()));
    unpack(&root, &second, AGENT_USAGE);
    assert_eq!(install(&root, &second, may), Ok(()));
    let running = root.running(may).unwrap();
    let both = root.version(&first).is_dir() && root.version(&second).is_dir();
    fs::remove_dir_all(&path).unwrap();
    assert_eq!(running.as_deref(), Some(second.as_str()), "the second build runs");
    assert!(both, "each build keeps a folder of its own");
}
