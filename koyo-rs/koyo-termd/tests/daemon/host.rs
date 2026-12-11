//! The host names and builds what it's asked for (`docs/remote.md` 6.5): the request says
//! what is wanted, a name after the shell, a command line, a terminal of no worktree, and the
//! daemon picks the free name, runs the line through the host's own shell and files the
//! terminal under no checkout.

use std::collections::BTreeSet;
use std::os::unix::net::UnixDatagram;
use std::path::Path;
use std::process::Command;
use std::sync::Arc;

use koyo_term_control::{
    ClientKind, NameFrom, Naming, OpenRequest, Place, Program, RequestBody, ResponseBody,
    Selector,
};

use super::{Client, DAEMON, StopOnDrop, WAIT, connect, test_dir, wait_until};

#[test]
fn two_opens_at_once_after_the_shell_get_two_names() {
    let dir = test_dir("host-names");
    let _stop = StopOnDrop(dir.clone());
    let cwd = dir.root().parent().unwrap().to_path_buf();
    let clients: Vec<Arc<Client>> = (0..2)
        .map(|_| Arc::new(connect(&dir, ClientKind::App)))
        .collect();
    let opening: Vec<_> = (clients.iter().cloned())
        .map(|client| {
            let cwd = cwd.clone();
            std::thread::spawn(move || {
                let program = Program::Argv {
                    program: "/bin/sh".into(),
                    args: vec!["-c".into(), "sleep 30".into()],
                };
                let place = Place::Worktree {
                    selector: Selector::Current,
                    cwd: Some(cwd),
                };
                client.opened(OpenRequest::new(place, Naming::Shell, program)).0.name
            })
        })
        .collect();
    let names: BTreeSet<String> = opening.into_iter().map(|t| t.join().unwrap()).collect();
    let shell = koyo_daemon::user_shell(std::env::var_os("SHELL")).unwrap();
    let base = shell.file_name().unwrap().to_string_lossy().into_owned();
    assert_eq!(names, BTreeSet::from([base.clone(), format!("{base}-2")]));

    let place = Place::Worktree {
        selector: Selector::Current,
        cwd: Some(cwd),
    };
    let after = OpenRequest::new(place, Naming::After(base.clone()), Program::Shell);
    assert_eq!(clients[0].opened(after).0.name, format!("{base}-3"));
}

/// A name made from what a terminal runs, after its shell or its program, is told apart from one
/// it was given, asked for by name or by a rename that changes it: a new shell for its tab on
/// another host is named after its own shell there for the one, and keeps the other.
#[test]
fn a_name_after_the_shell_or_a_program_is_made_and_one_asked_for_or_renamed_to_is_given() {
    let dir = test_dir("host-name-from");
    let _stop = StopOnDrop(dir.clone());
    let client = connect(&dir, ClientKind::App);
    let cwd = dir.root().parent().unwrap().to_path_buf();
    let open = |naming: Naming| {
        let place = Place::Worktree {
            selector: Selector::Current,
            cwd: Some(cwd.clone()),
        };
        let sleeps = Program::Line("sleep 30".into());
        client.opened(OpenRequest::new(place, naming, sleeps)).0
    };
    let shell = open(Naming::Shell);
    let after = open(Naming::After("dev".into()));
    let given = open(Naming::Exactly("server".into()));
    let from = [&shell, &after, &given].map(|terminal| terminal.name_from);
    assert_eq!(from, [NameFrom::Made, NameFrom::Made, NameFrom::Given]);
    assert_eq!(client.record(&shell.handle).name_from, NameFrom::Made, "as listed");

    let rename = |name: &str| {
        let renaming = RequestBody::Rename {
            handle: shell.handle.clone(),
            name: Some(name.to_owned()),
            title: None,
            labels: None,
        };
        client.connection.request(renaming).unwrap();
        client.record(&shell.handle)
    };
    let same = rename(&shell.name);
    assert_eq!(same.name_from, NameFrom::Made, "renamed to the name it has, it's still made");
    let renamed = rename("tests");
    assert_eq!((renamed.name.as_str(), renamed.name_from), ("tests", NameFrom::Given));
}

#[test]
fn a_line_runs_through_the_hosts_shell() {
    let dir = test_dir("host-line");
    let _stop = StopOnDrop(dir.clone());
    let client = connect(&dir, ClientKind::App);
    let home = dir.root().parent().unwrap().join("home");
    std::fs::create_dir_all(&home).unwrap();
    let place = Place::Worktree {
        selector: Selector::Current,
        cwd: Some(home.clone()),
    };
    let mut request = OpenRequest::new(
        place,
        Naming::Exactly("line".into()),
        Program::Line("echo \"through $0\"; sleep 30".into()),
    );
    let home = home.to_string_lossy().into_owned();
    request.env.insert("HOME".into(), home.clone());
    request.env.insert("ZDOTDIR".into(), home);
    let (terminal, _) = client.opened(request);
    let shell = koyo_daemon::user_shell(std::env::var_os("SHELL")).unwrap();
    let shell = shell.to_string_lossy().into_owned();
    assert_eq!(
        terminal.command,
        [shell.as_str(), "-lc", "echo \"through $0\"; sleep 30"]
    );
    let name = Path::new(&shell).file_name().unwrap().to_string_lossy();
    let screen = || client.screen(&terminal.handle).lines.join("\n");
    wait_until("the line's output", || screen().contains("through"));
    assert!(screen().contains(&*name), "{}", screen());
}

/// Started with no `SHELL`, as a service manager starts it, the daemon's shell is the one the
/// user database names: a terminal is named after it and a line runs through it.
#[test]
fn with_no_shell_set_the_daemon_takes_the_one_the_user_database_names() {
    let dir = test_dir("host-no-shell");
    let _stop = StopOnDrop(dir.clone());
    std::fs::create_dir_all(dir.root()).unwrap();
    let mut daemon = Command::new(DAEMON);
    daemon.env_remove("SHELL");
    koyo_daemon::start(&dir.daemon(), daemon).unwrap();
    let client = connect(&dir, ClientKind::App);
    let place = Place::Worktree {
        selector: Selector::Current,
        cwd: Some(dir.root().parent().unwrap().to_path_buf()),
    };
    let request = OpenRequest::new(place, Naming::Shell, Program::Line("sleep 30".into()));
    let (terminal, _) = client.opened(request);
    let named = koyo_daemon::user_shell(None).unwrap();
    let named = named.to_string_lossy();
    assert_eq!(terminal.command, [&*named, "-lc", "sleep 30"]);
    let base = Path::new(&*named).file_name().unwrap().to_string_lossy();
    assert_eq!(terminal.name, base);
}

/// Started by a service manager that waits to hear it's ready, the daemon tells it so once it
/// listens.
#[test]
fn the_daemon_tells_the_manager_that_started_it_once_it_is_ready() {
    let dir = test_dir("host-ready");
    let _stop = StopOnDrop(dir.clone());
    std::fs::create_dir_all(dir.root()).unwrap();
    let socket = dir.root().parent().unwrap().join("n");
    let manager = UnixDatagram::bind(&socket).unwrap();
    manager.set_read_timeout(Some(WAIT)).unwrap();
    let mut daemon = Command::new(DAEMON);
    daemon.env("NOTIFY_SOCKET", &socket);
    koyo_daemon::start(&dir.daemon(), daemon).unwrap();
    let mut said = [0; 64];
    let read = manager.recv(&mut said).unwrap();
    assert_eq!(&said[..read], b"READY=1");
}

/// A terminal asked for as of no worktree is of none, though its folder is a checkout, and is
/// listed so, not among the checkout's terminals; one of the checkout's, asked for from the same
/// folder, is the checkout's.
#[test]
fn a_terminal_of_no_worktree_is_of_none_though_its_folder_is_a_checkout() {
    let dir = test_dir("host-no-worktree");
    let _stop = StopOnDrop(dir.clone());
    let client = connect(&dir, ClientKind::App);
    let home = dir.root().parent().unwrap().join("home");
    std::fs::create_dir_all(home.join(".git")).unwrap();
    std::fs::write(home.join(".git/HEAD"), "ref: refs/heads/main\n").unwrap();
    let sleep = || Program::Line("sleep 30".into());
    let none = Place::NoWorktree { cwd: home.clone() };
    let (enrolment, _) =
        client.opened(OpenRequest::new(none, Naming::Exactly("enrol".into()), sleep()));
    let of_home = Place::Worktree {
        selector: Selector::Current,
        cwd: Some(home.clone()),
    };
    let (shell, _) =
        client.opened(OpenRequest::new(of_home, Naming::Exactly("shell".into()), sleep()));
    assert_eq!((enrolment.worktree, &enrolment.cwd), (None, &home));
    assert_eq!(
        shell.worktree.map(|worktree| worktree.path),
        Some(home.clone())
    );

    let listed = client.record(&enrolment.handle);
    assert_eq!(listed.worktree, None, "listed as of no worktree");
    let of_home = RequestBody::ListTerminals {
        worktree: Some(Selector::Path(home)),
        status: None,
    };
    let ResponseBody::Terminals { terminals } = client.connection.request(of_home).unwrap() else {
        panic!("no list");
    };
    let handles: Vec<_> = terminals
        .into_iter()
        .map(|summary| summary.record.handle)
        .collect();
    assert_eq!(
        handles,
        [shell.handle],
        "the checkout's terminals are its shell's alone"
    );
}

/// A program starts from the login shell's environment, its `PATH` the one the user's shell
/// has as a login shell, and the daemon reports nothing wrong with reading it.
#[test]
fn a_program_gets_the_login_shells_path_and_the_daemon_read_it_without_error() {
    let dir = test_dir("host-login");
    let _stop = StopOnDrop(dir.clone());
    let client = connect(&dir, ClientKind::App);
    let cwd = dir.root().parent().unwrap().to_path_buf();
    let writes = r#"printf '%s' "$PATH" > path.part && mv path.part path.txt; sleep 30"#;
    client.open("path", &cwd, &["/bin/sh", "-c", writes], false);
    let written = cwd.join("path.txt");
    wait_until("the program's PATH", || written.exists());
    let shell = koyo_daemon::user_shell(std::env::var_os("SHELL")).unwrap();
    let login = Command::new(&shell)
        .args(["-l", "-c", r#"printf '%s' "$PATH""#])
        .output()
        .unwrap();
    assert!(login.status.success());
    let path = std::fs::read_to_string(&written).unwrap();
    assert_eq!(path, String::from_utf8(login.stdout).unwrap());

    let diagnostics = match client
        .connection
        .request(RequestBody::Diagnostics { log_bytes: 0 })
        .unwrap()
    {
        ResponseBody::Diagnostics(diagnostics) => diagnostics,
        other => panic!("{other:?}"),
    };
    assert_eq!(diagnostics.environment_error, None, "PATH {path}");
}
