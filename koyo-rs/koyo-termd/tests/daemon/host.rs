//! The host builds what it's asked for: the request says what is wanted, the login shell, a
//! command line, a terminal of no worktree, and the daemon runs the shell or the line through
//! the host's own shell, says what it runs as a person reads it, and files the terminal under no
//! checkout.

use std::os::unix::net::UnixDatagram;
use std::path::Path;
use std::process::Command;

use koyo_term_control::{ClientKind, EventKind, OpenRequest, Place, Program, Selector};

use super::{DAEMON, StopOnDrop, WAIT, connect, test_dir, wait_until};

/// What a terminal runs reads as it was asked for, the login shell as the name of the host's
/// shell, and is what it's called until its program sets a title.
#[test]
fn a_terminal_is_called_what_it_runs_until_its_program_sets_a_title() {
    let dir = test_dir("host-runs");
    let _stop = StopOnDrop(dir.clone());
    let client = connect(&dir, ClientKind::App);
    let cwd = dir.root().parent().unwrap().to_path_buf();
    let open = |program: Program| {
        let place = Place::Worktree {
            selector: Selector::Current,
            cwd: Some(cwd.clone()),
        };
        client.opened(&OpenRequest::new(place, program))
    };
    let shell = koyo_daemon::user_shell(std::env::var_os("SHELL")).unwrap();
    let base = shell.file_name().unwrap().to_string_lossy().into_owned();
    assert_eq!(open(Program::Shell).display_title(), base);
    assert_eq!(open(Program::Line("sleep 30".into())).display_title(), "sleep 30");
    let sets_one = r"printf '\033]2;building\007'; sleep 30";
    let titled = open(Program::Line(sets_one.into()));
    assert_eq!(titled.display_title(), sets_one);
    client.event_until(&titled.handle, |kind| matches!(kind, EventKind::Title { .. }));
    assert_eq!(client.record(&titled.handle).display_title(), "building");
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
    let mut request =
        OpenRequest::new(place, Program::Line("echo \"through $0\"; sleep 30".into()));
    let home = home.to_string_lossy().into_owned();
    request.env.insert("HOME".into(), home.clone());
    request.env.insert("ZDOTDIR".into(), home);
    let terminal = client.opened(&request);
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
/// user database names: a line runs through it, and the login shell reads as its name.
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
    let request = OpenRequest::new(place.clone(), Program::Line("sleep 30".into()));
    let terminal = client.opened(&request);
    let named = koyo_daemon::user_shell(None).unwrap();
    let named = named.to_string_lossy();
    assert_eq!(terminal.command, [&*named, "-lc", "sleep 30"]);
    let base = Path::new(&*named).file_name().unwrap().to_string_lossy();
    let shell = client.opened(&OpenRequest::new(place, Program::Shell));
    assert_eq!(shell.runs, base);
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
    let enrolment = client.opened(&OpenRequest::new(none, sleep()));
    let of_home = Place::Worktree {
        selector: Selector::Current,
        cwd: Some(home.clone()),
    };
    let shell = client.opened(&OpenRequest::new(of_home, sleep()));
    assert_eq!((enrolment.worktree, &enrolment.cwd), (None, &home));
    assert_eq!(
        shell.worktree.map(|worktree| worktree.path),
        Some(home.clone())
    );

    let listed = client.record(&enrolment.handle);
    assert_eq!(listed.worktree, None, "listed as of no worktree");
    let of_home = Selector::Path(home);
    let terminals = client.connection.list_terminals(Some(&of_home)).unwrap();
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
/// has as a login shell.
#[test]
fn a_program_gets_the_login_shells_path() {
    let dir = test_dir("host-login");
    let _stop = StopOnDrop(dir.clone());
    let client = connect(&dir, ClientKind::App);
    let cwd = dir.root().parent().unwrap().to_path_buf();
    let writes = r#"printf '%s' "$PATH" > path.part && mv path.part path.txt; sleep 30"#;
    client.open(&cwd, &["/bin/sh", "-c", writes]);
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
}
