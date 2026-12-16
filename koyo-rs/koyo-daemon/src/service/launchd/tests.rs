use std::ffi::OsStr;
use std::path::Path;

use super::*;
use crate::DaemonDir;
use crate::service::fake::{Fake, scratch};

/// The workspace service's job for the data folder `/data/koyo`, run by the app.
fn job() -> Job {
    let dir = DaemonDir::new("/data/koyo/workspace", "workspace");
    let program = Path::new("/Applications/Koyo.app/Contents/MacOS/koyo");
    let environment = [("KOYO_DATA_DIR", OsStr::new("/data/koyo"))];
    Job::of(&dir, program, &["workspace"], &environment).unwrap()
}

#[test]
fn a_jobs_list_runs_the_daemons_command_in_its_folder_and_says_its_session() {
    let list = String::from_utf8(property_list(&job(), Session::Background).unwrap()).unwrap();
    assert_eq!(
        list,
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
	<key>Label</key>
	<string>codes.koyo.desktop.f35bad4dba8a.workspace</string>
	<key>ProgramArguments</key>
	<array>
		<string>/Applications/Koyo.app/Contents/MacOS/koyo</string>
		<string>workspace</string>
		<string>--dir</string>
		<string>/data/koyo/workspace</string>
	</array>
	<key>WorkingDirectory</key>
	<string>/data/koyo/workspace</string>
	<key>EnvironmentVariables</key>
	<dict>
		<key>KOYO_DATA_DIR</key>
		<string>/data/koyo</string>
	</dict>
	<key>StandardErrorPath</key>
	<string>/data/koyo/workspace/workspace.log</string>
	<key>RunAtLoad</key>
	<true/>
	<key>KeepAlive</key>
	<true/>
	<key>ProcessType</key>
	<string>Interactive</string>
	<key>LimitLoadToSessionType</key>
	<string>Background</string>
</dict>
</plist>"#
    );
}

#[test]
fn unregistering_boots_the_job_out_of_the_domain_its_list_names_and_deletes_the_list() {
    let root = scratch("launchd-unregister");
    let manager = Fake::new(&root, root.join("loaded"), false);
    let job = job();
    register(&job, &manager).unwrap();
    manager.ran();
    unregister(job.label(), &manager).unwrap();
    let target = format!("user/501/{}", job.label());
    assert_eq!(
        manager.ran(),
        [
            format!("print {target}"),
            format!("bootout {target}"),
            format!("print {target}"),
        ]
    );
    assert!(!root.join(format!("{}.plist", job.label())).exists());
    assert!(manager.loaded().is_empty());
    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn a_job_unregistered_by_its_own_daemon_has_its_list_gone_before_the_boot_out_ends_it() {
    let root = scratch("launchd-unregister-own");
    let manager = Fake::new(&root, root.join("loaded"), true).asked_by_its_daemon();
    let job = job();
    register(&job, &manager).unwrap();
    manager.ran();
    unregister_own(job.label(), &manager).unwrap_err();
    let target = format!("gui/501/{}", job.label());
    assert_eq!(
        manager.ran(),
        [format!("print {target}"), format!("bootout {target}")]
    );
    assert!(!root.join(format!("{}.plist", job.label())).exists());
    assert!(manager.loaded().is_empty());
    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn a_job_restarted_by_its_own_daemon_is_kickstarted_and_ends_the_daemon_as_it_asks() {
    let root = scratch("launchd-restart-own");
    let manager = Fake::new(&root, root.join("loaded"), true).asked_by_its_daemon();
    let job = job();
    register(&job, &manager).unwrap();
    manager.ran();
    let error = restart_own(job.label(), &manager).unwrap_err();
    assert_eq!(error.to_string(), "the daemon that asked has ended");
    let target = format!("gui/501/{}", job.label());
    assert_eq!(
        manager.ran(),
        [format!("kickstart -k {target}")]
    );
    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn a_job_whose_list_is_there_and_that_is_loaded_nowhere_has_its_list_deleted_alone() {
    let root = scratch("launchd-unregister-own-unloaded");
    let manager = Fake::new(&root, root.join("loaded"), false);
    let job = job();
    register(&job, &manager).unwrap();
    let target = format!("user/501/{}", job.label());
    let booted_out = manager.run(&[OsStr::new("bootout"), OsStr::new(&target)]);
    assert!(booted_out.unwrap().succeeded(), "as after a restart");
    manager.ran();
    unregister_own(job.label(), &manager).unwrap();
    assert_eq!(manager.ran(), [format!("print {target}")]);
    assert!(!root.join(format!("{}.plist", job.label())).exists());
    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn a_registered_job_not_loaded_is_loaded_to_start_it() {
    let root = scratch("launchd-not-loaded");
    let job = job();
    let file = root.join(format!("{}.plist", job.label()));
    fs::write(&file, property_list(&job, Session::Background).unwrap()).unwrap();
    let manager = Fake::new(&root, root.join("loaded"), false);
    start(job.label(), &manager).unwrap();
    let target = format!("user/501/{}", job.label());
    assert_eq!(
        manager.ran(),
        [
            format!("print {target}"),
            format!("bootstrap user/501 {}", file.display()),
        ]
    );
    assert_eq!(manager.loaded(), [target]);
    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn a_list_written_again_runs_nothing_until_the_jobs_next_restart_loads_it() {
    let root = scratch("launchd-rewrite");
    let manager = Fake::new(&root, root.join("loaded"), true);
    register(&job(), &manager).unwrap();
    manager.ran();
    let dir = DaemonDir::new("/data/koyo/workspace", "workspace");
    let installed = Path::new("/data/koyo/install/current/Koyo.app/Contents/MacOS/koyo");
    let environment = [("KOYO_DATA_DIR", OsStr::new("/data/koyo"))];
    let moved = Job::of(&dir, installed, &["workspace"], &environment).unwrap();
    assert_eq!(standing(&moved, &manager).unwrap(), Standing::Stale);

    rewrite(&moved, &manager).unwrap();
    assert!(manager.ran().is_empty(), "the daemon runs on as it was");
    assert_eq!(standing(&moved, &manager).unwrap(), Standing::Current);
    restart(moved.label(), &manager).unwrap();
    let target = format!("gui/501/{}", moved.label());
    let file = root.join(format!("{}.plist", moved.label()));
    assert_eq!(
        manager.ran(),
        [
            format!("print {target}"),
            format!("bootout {target}"),
            format!("print {target}"),
            format!("bootstrap gui/501 {}", file.display()),
        ]
    );
    let loaded = fs::read(&file).unwrap();
    assert!(String::from_utf8_lossy(&loaded).contains("install/current/Koyo.app"));
    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn starting_a_job_never_registered_says_so_and_runs_nothing() {
    let root = scratch("launchd-unknown");
    let manager = Fake::new(&root, root.join("loaded"), true);
    let error = start(job().label(), &manager).unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::NotFound);
    assert!(manager.ran().is_empty());
    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn at_the_screen_the_apps_jobs_loaded_over_ssh_move_to_the_screens_domain() {
    let root = scratch("launchd-take-over");
    let (term, workspace) = (
        DaemonDir::new("/data/koyo/term", "daemon"),
        DaemonDir::new("/data/koyo/workspace", "workspace"),
    );
    let program = Path::new("/Applications/Koyo.app/Contents/MacOS/koyo");
    let jobs = [
        Job::of(&term, program, &["termd"], &[]).unwrap(),
        Job::of(&workspace, program, &["workspace"], &[]).unwrap(),
    ];
    let manager = Fake::new(&root, root.join("loaded"), false);
    take_over(&jobs, &manager).unwrap();
    assert_eq!(
        manager.ran(),
        ["print gui/501"],
        "nobody at the screen: nothing to move"
    );
    for job in &jobs {
        register(job, &manager).unwrap();
    }
    assert!(in_background(jobs[0].label(), &manager).unwrap());
    manager.at_the_screen(true);
    let moving: Vec<_> = (loaded_over_ssh(&jobs, &manager).unwrap().iter())
        .map(|job| job.label().to_owned())
        .collect();
    assert_eq!(moving, [jobs[0].label(), jobs[1].label()]);
    manager.ran();
    take_over(&jobs, &manager).unwrap();
    let mut expected = vec!["print gui/501".to_owned()];
    for job in &jobs {
        let (file, gone) = (
            root.join(format!("{}.plist", job.label())),
            format!("user/501/{}", job.label()),
        );
        expected.extend([
            "print gui/501".to_owned(),
            format!("print {gone}"),
            format!("bootout {gone}"),
            format!("print {gone}"),
            format!("bootstrap gui/501 {}", file.display()),
        ]);
        assert_eq!(recorded(&file).unwrap(), Some(Session::Aqua));
    }
    assert_eq!(manager.ran(), expected);
    let loaded: Vec<_> = jobs
        .iter()
        .map(|job| format!("gui/501/{}", job.label()))
        .collect();
    assert_eq!(manager.loaded(), loaded);
    take_over(&jobs, &manager).unwrap();
    assert_eq!(
        manager.ran(),
        ["print gui/501"],
        "one set: nothing left to move"
    );
    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn a_job_stands_as_its_list_says_it_in_the_session_the_list_names() {
    let root = scratch("launchd-standing");
    let job = job();
    let manager = Fake::new(&root, root.join("loaded"), false);
    assert_eq!(standing(&job, &manager).unwrap(), Standing::Unregistered);
    let file = root.join(format!("{}.plist", job.label()));
    fs::write(&file, property_list(&job, Session::Background).unwrap()).unwrap();
    assert_eq!(standing(&job, &manager).unwrap(), Standing::Current);
    let dir = DaemonDir::new("/data/koyo/workspace", "workspace");
    let moved = Path::new("/Applications/Koyo Dev.app/Contents/MacOS/koyo");
    let other = Job::of(&dir, moved, &["workspace"], &[]).unwrap();
    assert_eq!(standing(&other, &manager).unwrap(), Standing::Stale);
    assert!(manager.ran().is_empty(), "launchd isn't asked");
    fs::remove_dir_all(&root).unwrap();
}
