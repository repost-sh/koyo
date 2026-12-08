//! A terminal's exec: its output, its window's size and resize, and its status; a login shell or
//! none; and its pid record, the program's, there while it runs and removed once it has been
//! waited for or dropped.

use std::fs;
use std::io::Write as _;

use koyo_place::{Config, Exec, Shell, SignalError, Size, Terminal};

use super::{Web, in_terminal, read_to_end, read_until, records, strings, web};

const RECORD: &str = r#"echo $$ >"$0" && exec "$@""#;

/// The argv the last exec was asked for, its pid record's path in the layout's records folder.
fn last_argv(web: &Web) -> Vec<String> {
    let mut argv = web.standin.execs().pop().unwrap().argv;
    let record = format!("{}/koyo-exec-", web.layout.records);
    assert!(argv[3].starts_with(&record), "{argv:?}");
    "<record>".clone_into(&mut argv[3]);
    argv
}

#[test]
fn a_terminal_exec_has_its_size_is_told_of_a_resize_and_exits_with_its_status() {
    let web = web("place-terminal");
    let argv = strings(&["/bin/sh", "-c", "echo $$; stty size; read line; stty size; exit 3"]);
    let environment = Config::new();
    let exec = Exec { argv: &argv, cwd: &web.checkout, environment: &environment };
    let size = Size { width: 80, height: 24 };
    let Terminal { mut input, mut output, running } =
        web.container.start_terminal(&exec, Shell::Plain, size).unwrap();
    let started = String::from_utf8(read_until(&mut output, b"24 80\r\n")).unwrap();
    let record = fs::read_to_string(&web.standin.execs()[0].argv[3]).unwrap();
    assert_eq!(started, format!("{}\r\n24 80\r\n", record.trim_end()));

    running.resize(Size { width: 100, height: 30 }).unwrap();
    web.standin.wait_for("resized 100x30");
    input.write_all(b"\n").unwrap();
    assert_eq!(read_until(&mut output, b"30 100\r\n"), b"\r\n30 100\r\n");
    assert_eq!(read_to_end(output), b"");
    assert_eq!(running.wait(), Ok(3));
    assert_eq!(records(&web), Vec::<String>::new());
    assert!(matches!(running.signal("TERM"), Err(SignalError::Unsent { .. })));
}

#[test]
fn a_terminal_exec_dropped_before_its_end_is_ended_and_its_record_removed() {
    let web = web("place-terminal-dropped");
    let argv = strings(&["/bin/sh", "-c", "echo started; exec sleep 30"]);
    let environment = Config::new();
    let exec = Exec { argv: &argv, cwd: &web.checkout, environment: &environment };
    let size = Size { width: 80, height: 24 };
    let Terminal { input, mut output, running } =
        web.container.start_terminal(&exec, Shell::Plain, size).unwrap();
    read_until(&mut output, b"started\r\n");
    assert_eq!(records(&web).len(), 1);

    drop(running);
    assert_eq!(records(&web), Vec::<String>::new());
    web.standin.wait_for("killed");
    drop((input, output));
}

#[test]
fn a_login_exec_loads_the_profile_first_and_a_plain_one_runs_the_program_alone() {
    let web = web("place-terminal-login");
    let profile = "echo from the profile\n";
    let path = format!("{}/.profile", web.layout.home);
    web.container.write(&path, profile.as_bytes(), 0o644).unwrap();
    let program = ["/bin/sh", "-c", "echo program"];
    let argv = strings(&program);
    let environment = Config::new();
    let exec = Exec { argv: &argv, cwd: &web.checkout, environment: &environment };

    let login = in_terminal(&web, &exec, Shell::Login);
    assert_eq!(login, ("from the profile\r\nprogram\r\n".to_owned(), 0));
    let shell = ["/bin/sh", "-c", RECORD, "<record>", "/bin/bash", "-l", "-c", r#"exec "$@""#];
    assert_eq!(last_argv(&web), strings(&[&shell[..], &["bash"], &program[..]].concat()));

    let plain = in_terminal(&web, &exec, Shell::Plain);
    assert_eq!(plain, ("program\r\n".to_owned(), 0));
    let recorder = ["/bin/sh", "-c", RECORD, "<record>"];
    assert_eq!(last_argv(&web), strings(&[&recorder[..], &program[..]].concat()));
}
