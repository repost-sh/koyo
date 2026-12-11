use std::ffi::OsStr;
use std::path::Path;

use super::*;
use crate::DaemonDir;
use crate::service::fake::{Fake, Linger, scratch};

/// The terminal daemon's job for the data folder `/data/koyo`, run by a headless host whose
/// program and folder are spelt to be quoted.
fn job() -> Job {
    let dir = DaemonDir::new("/data/koyo/term", "daemon");
    let program = Path::new("/opt/koyo 100%/bin/koyo");
    let environment = [
        ("KOYO_DATA_DIR", OsStr::new("/data/koyo")),
        ("GREETING", OsStr::new("say \"$HOME\" \\ 50%")),
    ];
    Job::of(&dir, program, &["termd"], &environment).unwrap()
}

#[test]
fn a_unit_runs_the_daemons_command_in_its_folder_and_always_again() {
    assert_eq!(
        unit(&job()),
        r#"[Service]
ExecStart="/opt/koyo 100%%/bin/koyo" "termd" "--dir" "/data/koyo/term"
WorkingDirectory=/data/koyo/term
Environment="KOYO_DATA_DIR=/data/koyo"
Environment="GREETING=say \"$HOME\" \\ 50%%"
StandardError=append:/data/koyo/term/daemon.log
Restart=always

[Install]
WantedBy=default.target
"#
    );
}

#[test]
fn a_unit_after_another_wants_it_and_starts_once_its_daemon_says_it_is_ready() {
    let terminal = job().notifying();
    let dir = DaemonDir::new("/data/koyo/workspace", "workspace");
    let program = Path::new("/opt/koyo/bin/koyo");
    let workspace = (Job::of(&dir, program, &["workspace"], &[]).unwrap()).after(&terminal);
    let after = format!("{}.service", terminal.label());
    assert_eq!(
        unit(&workspace),
        format!(
            r#"[Unit]
Wants={after}
After={after}

[Service]
ExecStart="/opt/koyo/bin/koyo" "workspace" "--dir" "/data/koyo/workspace"
WorkingDirectory=/data/koyo/workspace
StandardError=append:/data/koyo/workspace/workspace.log
Restart=always

[Install]
WantedBy=default.target
"#
        )
    );
    assert!(
        unit(&terminal).starts_with("[Service]\nType=notify\nExecStart="),
        "{}",
        unit(&terminal)
    );
}

#[test]
fn registering_writes_the_unit_enables_it_and_restarts_it() {
    let root = scratch("systemd-register");
    let manager = Fake::new(&root, root.join("loaded"), false);
    let job = job();
    register(&job, &manager).unwrap();
    let name = format!("{}.service", job.label());
    assert_eq!(fs::read_to_string(root.join(&name)).unwrap(), unit(&job));
    assert_eq!(
        manager.ran(),
        [
            "daemon-reload".to_owned(),
            format!("enable {name}"),
            format!("restart {name}"),
        ]
    );
    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn unregistering_disables_and_stops_the_unit_and_deletes_it() {
    let root = scratch("systemd-unregister");
    let manager = Fake::new(&root, root.join("loaded"), false);
    let job = job();
    register(&job, &manager).unwrap();
    manager.ran();
    unregister(job.label(), &manager).unwrap();
    let name = format!("{}.service", job.label());
    assert_eq!(
        manager.ran(),
        [format!("disable --now {name}"), "daemon-reload".to_owned()]
    );
    assert!(!root.join(&name).exists());
    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn a_unit_unregistered_by_its_own_daemon_is_deleted_first_and_its_stop_asked_without_waiting() {
    let root = scratch("systemd-unregister-own");
    let job = job();
    register(&job, &Fake::new(&root, root.join("loaded"), false)).unwrap();
    let manager = Fake::new(&root, root.join("loaded"), false).asked_by_its_daemon();
    unregister_own(job.label(), &manager).unwrap();
    let name = format!("{}.service", job.label());
    assert_eq!(
        manager.ran(),
        [
            format!("disable {name}"),
            "daemon-reload".to_owned(),
            format!("--no-block stop {name}"),
        ]
    );
    assert!(!root.join(&name).exists());
    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn a_unit_restarted_by_its_own_daemon_is_asked_without_waiting_for_its_end() {
    let root = scratch("systemd-restart-own");
    let manager = Fake::new(&root, root.join("loaded"), false).asked_by_its_daemon();
    let label = job().label().to_owned();
    let name = format!("{label}.service");
    restart_own(&label, &manager).unwrap();
    assert_eq!(manager.ran(), [format!("--no-block restart {name}")]);
    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn a_unit_is_started_and_restarted_by_its_name() {
    let root = scratch("systemd-start");
    let manager = Fake::new(&root, root.join("loaded"), false);
    let label = job().label().to_owned();
    start(&label, &manager).unwrap();
    restart(&label, &manager).unwrap();
    assert_eq!(
        manager.ran(),
        [
            format!("start {label}.service"),
            format!("restart {label}.service"),
        ]
    );
    assert_eq!(
        file(&manager, &label),
        root.join(format!("{label}.service"))
    );
    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn a_user_is_let_linger_where_they_may_and_else_named_for_an_administrator() {
    let root = scratch("systemd-linger");
    let state = "loginctl show-user 501 --property=Linger --value".to_owned();
    let enable = "loginctl --no-ask-password enable-linger".to_owned();

    let lingering = Fake::new(&root, root.join("loaded"), false);
    assert_eq!(linger(&lingering).unwrap(), None);
    assert_eq!(
        lingering.ran(),
        std::slice::from_ref(&state),
        "lingering is left as is"
    );

    let oneself = Fake::new(&root, root.join("loaded"), false);
    oneself.lingering(Linger::OnAsking);
    assert_eq!(linger(&oneself).unwrap(), None);
    assert_eq!(oneself.ran(), [state.clone(), enable.clone()]);

    let refused = Fake::new(&root, root.join("loaded"), false);
    refused.lingering(Linger::ByAdministrator);
    let id = std::process::Command::new("id")
        .arg("-un")
        .output()
        .unwrap();
    let user = String::from_utf8(id.stdout).unwrap().trim().to_owned();
    assert_eq!(linger(&refused).unwrap(), Some(user));
    assert_eq!(refused.ran(), [state, enable]);
    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn a_job_stands_unregistered_then_as_written_then_stale_till_its_unit_is_written_again() {
    let root = scratch("systemd-standing");
    let manager = Fake::new(&root, root.join("loaded"), false);
    let job = job();
    assert_eq!(standing(&job, &manager).unwrap(), Standing::Unregistered);
    register(&job, &manager).unwrap();
    assert_eq!(standing(&job, &manager).unwrap(), Standing::Current);
    let notifying = job.notifying();
    assert_eq!(standing(&notifying, &manager).unwrap(), Standing::Stale);
    manager.ran();
    rewrite(&notifying, &manager).unwrap();
    assert_eq!(manager.ran(), ["daemon-reload".to_owned()], "written, never restarted");
    assert_eq!(standing(&notifying, &manager).unwrap(), Standing::Current);
    fs::remove_dir_all(&root).unwrap();
}
