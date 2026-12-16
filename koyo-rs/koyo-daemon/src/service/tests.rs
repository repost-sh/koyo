use std::cell::Cell;
use std::path::Path;
use std::process::Command;
use std::time::Duration;

use super::fake::{Fake, Runs, scratch};
use super::*;
use crate::{claim, connect_once_started, stop_through};

#[test]
fn the_apps_own_folder_has_plain_labels() {
    let own = Path::new("/Users/someone/Library/Application Support/codes.koyo.desktop");
    let term = DaemonDir::new(own.join("term"), "daemon");
    assert_eq!(label_beside(&term, Some(own)), "codes.koyo.desktop.daemon");
    let own = own_data_dir().unwrap();
    let workspace = DaemonDir::new(own.join("workspace"), "workspace");
    assert_eq!(label(&workspace), "codes.koyo.desktop.workspace");
}

#[test]
fn another_folder_has_labels_of_its_own_however_it_is_spelt() {
    let own = Path::new("/Users/someone/Library/Application Support/codes.koyo.desktop");
    let workspace = DaemonDir::new("/data/koyo/workspace", "workspace");
    let gateway = DaemonDir::new("/data/koyo/gateway", "gateway");
    assert_eq!(
        label_beside(&workspace, Some(own)),
        "codes.koyo.desktop.f35bad4dba8a.workspace"
    );
    assert_eq!(
        label_beside(&gateway, None),
        "codes.koyo.desktop.f35bad4dba8a.gateway"
    );
    let spelt = DaemonDir::new("/data//koyo/./workspace/", "workspace");
    assert_eq!(
        label_beside(&spelt, Some(own)),
        label_beside(&workspace, Some(own))
    );
    let elsewhere = DaemonDir::new("/data/koyo-dev/workspace", "workspace");
    assert_ne!(
        label_beside(&elsewhere, Some(own)),
        label_beside(&workspace, Some(own))
    );
}

#[test]
fn a_path_that_isnt_utf8_cant_be_in_a_job() {
    use std::os::unix::ffi::OsStrExt as _;
    let dir = DaemonDir::new("/data/koyo/workspace", "workspace");
    let program = Path::new(OsStr::from_bytes(b"/opt/\xff/koyo"));
    let error = Job::of(&dir, program, &[], &[]).unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
}

/// A daemon in its own scratch folder, and a manager that runs it as its job once registered,
/// then ended, so that only starting it makes it listen.
fn kept(name: &str) -> (PathBuf, DaemonDir, Fake) {
    let root = scratch(name);
    let dir = DaemonDir::new(root.join("data").join("workspace"), "workspace");
    let manager =
        Fake::new(root.join("jobs"), root.join("loaded"), true).running(&dir, Runs::Socket(1));
    let job = Job::of(&dir, Path::new("/opt/koyo/bin/koyo"), &["workspace"], &[]).unwrap();
    job.register(&manager).unwrap();
    manager.end_all();
    manager.ran();
    (root, dir, manager)
}

/// What launchd is told to restart the job `label` registered in `root`'s jobs: loaded again, its
/// list read as it is now.
#[cfg(target_os = "macos")]
fn reloaded(root: &Path, label: &str) -> [String; 4] {
    let file = root.join("jobs").join(format!("{label}.plist"));
    [
        format!("print gui/501/{label}"),
        format!("bootout gui/501/{label}"),
        format!("print gui/501/{label}"),
        format!("bootstrap gui/501 {}", file.display()),
    ]
}

#[test]
fn a_client_starts_a_daemon_whose_job_is_registered_through_its_manager() {
    let (root, dir, manager) = kept("connect-registered");
    assert!(connect(&dir.socket()).is_err(), "it isn't running");
    let spawn = || -> Command { panic!("a client spawned a daemon its manager keeps") };
    connect_once_started(&dir, spawn, &manager).unwrap();
    let label = label(&dir);
    #[cfg(target_os = "macos")]
    let started = [
        format!("print gui/501/{label}"),
        format!("kickstart gui/501/{label}"),
    ];
    #[cfg(target_os = "linux")]
    let started = [format!("start {label}.service")];
    assert_eq!(manager.ran(), started);
    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn a_client_spawns_a_daemon_with_no_job_itself() {
    let root = scratch("connect-unregistered");
    let dir = DaemonDir::new(root.join("data").join("workspace"), "workspace");
    let manager =
        Fake::new(root.join("jobs"), root.join("loaded"), true).running(&dir, Runs::Socket(1));
    let spawned = Cell::new(false);
    let spawn = || {
        spawned.set(true);
        let mut daemon = Command::new("/bin/sh");
        daemon.args(["-c", "exit 1"]);
        daemon
    };
    let error = connect_once_started(&dir, spawn, &manager).unwrap_err();
    assert!(error.to_string().contains("didn't start"), "{error}");
    assert!(spawned.get());
    assert!(manager.ran().is_empty(), "the manager has no part in it");
    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn stopping_a_daemon_whose_job_is_registered_has_its_manager_restart_it() {
    let (root, dir, manager) = kept("stop-registered");
    let ask = |_| -> bool { panic!("a client stopped a daemon its manager keeps") };
    stop_through(&dir, ask, &manager).unwrap();
    let label = label(&dir);
    #[cfg(target_os = "macos")]
    let restarted = reloaded(&root, &label);
    #[cfg(target_os = "linux")]
    let restarted = [format!("restart {label}.service")];
    assert_eq!(manager.ran(), restarted);
    assert!(connect(&dir.socket()).is_ok(), "it runs again");
    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn stopping_waits_for_a_daemon_that_no_longer_listens_to_let_go_of_its_folder() {
    let root = scratch("stop-finishing");
    let dir = DaemonDir::new(root.join("data").join("workspace"), "workspace");
    let manager = Fake::new(root.join("jobs"), root.join("loaded"), true);
    fs::create_dir_all(dir.root()).unwrap();
    let finishing = fs::File::create(dir.lock()).unwrap();
    finishing.lock().unwrap();
    let ends = std::thread::spawn(move || {
        std::thread::park_timeout(Duration::from_millis(300));
        drop(finishing);
    });
    let ask = |_| -> bool { panic!("a daemon that no longer listens was asked to stop") };
    stop_through(&dir, ask, &manager).unwrap();
    claim(&dir, "koyo-workspaced", (2, "")).expect("the folder is free once stop returns");
    ends.join().unwrap();
    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn a_daemon_unregistered_is_its_clients_to_start_again() {
    let (root, dir, manager) = kept("unregister");
    unregister(&dir, &manager).unwrap();
    assert!(!registered(&dir, &manager).unwrap());
    manager.ran();
    stop_through(&dir, |_| true, &manager).unwrap();
    assert!(manager.ran().is_empty(), "nothing listens: nothing to stop");
    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn a_job_never_registered_is_nothing_to_unregister() {
    let root = scratch("unregister-unknown");
    let manager = Fake::new(&root, root.join("loaded"), true);
    let unregisters: [fn(&str, &Fake) -> io::Result<()>; 4] = [
        launchd::unregister,
        launchd::unregister_own,
        systemd::unregister,
        systemd::unregister_own,
    ];
    for unregister in unregisters {
        unregister("codes.koyo.desktop.unknown", &manager).unwrap();
    }
    assert!(manager.ran().is_empty(), "nothing registered, nothing to do");
    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn a_daemon_tells_the_manager_waiting_to_hear_that_it_is_ready_and_none_waiting_hears_nothing() {
    use std::os::unix::net::UnixDatagram;
    let root = scratch("rd");
    let socket = root.join("n");
    let manager = UnixDatagram::bind(&socket).unwrap();
    Readiness::of(Some(socket.into_os_string())).ready().unwrap();
    let mut said = [0; 64];
    let read = manager.recv(&mut said).unwrap();
    assert_eq!(&said[..read], b"READY=1");
    Readiness::of(None).ready().unwrap();
    fs::remove_dir_all(&root).unwrap();
}

#[cfg(target_os = "linux")]
#[test]
fn a_manager_listening_on_an_abstract_socket_hears_it_too() {
    use std::os::linux::net::SocketAddrExt as _;
    use std::os::unix::net::{SocketAddr, UnixDatagram};
    let name = format!("koyo-ready-{}", std::process::id());
    let address = SocketAddr::from_abstract_name(name.as_bytes()).unwrap();
    let manager = UnixDatagram::bind_addr(&address).unwrap();
    Readiness::of(Some(format!("@{name}").into())).ready().unwrap();
    let mut said = [0; 64];
    let read = manager.recv(&mut said).unwrap();
    assert_eq!(&said[..read], b"READY=1");
}
