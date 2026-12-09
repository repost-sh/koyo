//! A signal, by name, as a second exec that reads the first's pid record: to the foreground job
//! of a terminal's, the shell left running; to a piped exec's own process group, which is sent
//! TERM too once its program has ended. A script of the person's is sent nothing, and what it
//! left running runs on.

use std::fs;
use std::io::Write as _;
use std::thread;
use std::time::{Duration, Instant};

use koyo_place::{Config, Exec, Piped, Run, Shell, Size, Terminal};

use super::{given, placed, read_to_end, read_until, records, strings, web};

const FOREGROUND: &str = concat!(
    r#"read -r p <"$1" && read -r s <"/proc/$p/stat" && "#,
    r#"set -- ${s##*) } && kill -s "$0" -- "-$6""#,
);
pub(super) const GROUP: &str = r#"read -r p <"$1" && kill -s "$0" -- "-$p""#;

#[test]
fn a_signal_reaches_the_foreground_job_of_a_terminal_and_the_shell_lives_on() {
    let web = web("place-signal-terminal");
    let argv = strings(&["/bin/sh", "-i"]);
    let environment = Config::new();
    let exec = Exec { argv: &argv, cwd: &web.checkout, environment: &environment };
    let size = Size { width: 80, height: 24 };
    let Terminal { mut input, mut output, running } =
        web.container.start_terminal(&exec, Shell::Plain, size).unwrap();
    input
        .write_all(b"sh -c 'echo \"sta\"\"rted\"; exec sleep 30'; echo \"slept $?\"\n")
        .unwrap();
    read_until(&mut output, b"started\r\n");
    running.signal("TERM").unwrap();
    read_until(&mut output, b"slept 143\r\n");
    input.write_all(b"echo \"al\"\"ive\"\n").unwrap();
    read_until(&mut output, b"alive\r\n");
    input.write_all(b"exit 5\n").unwrap();
    read_to_end(output);
    assert_eq!(running.wait(), Ok(5));

    let execs = web.standin.execs();
    let record = &execs[0].argv[4];
    let signal = &execs[1];
    assert_eq!(signal.argv, strings(&["/bin/sh", "-c", FOREGROUND, "TERM", record]));
    assert_eq!((signal.user, signal.group, signal.cwd.as_str()), (1000, 1000, "/"));
    assert_eq!(execs.len(), 2);
}

#[test]
fn a_signal_reaches_a_piped_execs_process_group() {
    let web = web("place-signal-piped");
    let program =
        r#"trap 'echo caught' TERM; sh -c 'echo ready; exec sleep 30'; echo "child ended $?""#;
    let argv = strings(&["/bin/sh", "-c", program]);
    let environment = Config::new();
    let exec = Exec { argv: &argv, cwd: &web.checkout, environment: &environment };
    let Piped { stdin, mut stdout, stderr, running } =
        web.container.start(&exec, Shell::Plain).unwrap();
    drop(stdin);
    read_until(&mut stdout, b"ready\n");
    running.signal("TERM").unwrap();
    assert_eq!(read_to_end(stdout), b"caught\nchild ended 143\n");
    assert_eq!(read_to_end(stderr), b"Terminated\n");
    assert_eq!(running.wait(), Ok(0));

    let execs = web.standin.execs();
    let record = &execs[0].argv[6];
    assert_eq!(execs[1].argv, strings(&["/bin/sh", "-c", GROUP, "TERM", record]));
}

#[test]
fn what_a_piped_program_left_running_in_its_group_ends_with_it() {
    let web = web("place-signal-left");
    let program = "sleep 300 </dev/null >/dev/null 2>&1 & echo $!";
    let argv = strings(&["/bin/sh", "-c", program]);
    let environment = Config::new();
    let exec = Exec { argv: &argv, cwd: &web.checkout, environment: &environment };
    let Piped { stdin, stdout, stderr, running } =
        web.container.start(&exec, Shell::Plain).unwrap();
    drop(stdin);
    let printed = String::from_utf8(read_to_end(stdout)).unwrap();
    assert_eq!(read_to_end(stderr), b"");
    assert_eq!(running.wait(), Ok(0));

    let left = printed.trim_end();
    assert!(ends(left), "the sleep {left} outlived its program");
    assert!(records(&web).is_empty());
    let execs = web.standin.execs();
    assert_eq!(execs[1].argv, strings(&["/bin/sh", "-c", GROUP, "TERM", &execs[0].argv[6]]));
    assert_eq!(execs.len(), 2);
}

#[test]
fn what_a_script_left_running_runs_on_after_it() {
    let web = web("place-script-left");
    let program = ["/bin/sh", "-c", "sleep 300 </dev/null >/dev/null 2>&1 & echo $!"];
    let argv = strings(&program);
    let environment = Config::new();
    let exec = Exec { argv: &argv, cwd: &web.checkout, environment: &environment };
    let Run { stdin, stdout, stderr, process } = web.container.run_script(&exec).unwrap();
    drop(stdin);
    let printed = String::from_utf8(read_to_end(stdout)).unwrap();
    assert_eq!(read_to_end(stderr), b"");
    assert_eq!(process.wait(), Ok(0));

    let left = printed.trim_end();
    let runs = lives(left);
    drop(std::process::Command::new("kill").arg(left).status());
    assert!(runs, "the sleep {left} ended with its script");
    let execs = web.standin.execs();
    let aside = given(r#"exec "$@" 3>&1 1>&2"#);
    let login = ["/bin/bash", "-l", "-c", r#"exec 1>&3 3>&-; exec "$@""#, "bash"];
    let shell = [&["/bin/sh", "-c", &aside, "<given>"][..], &login[..], &program[..]].concat();
    assert_eq!(placed(&web, execs[0].argv.clone()), strings(&shell));
    assert_eq!(execs.len(), 1);
    assert!(records(&web).is_empty());
}

/// Whether the process `pid` runs: it is there, and not dead and waiting to be reaped.
fn lives(pid: &str) -> bool {
    let stat = fs::read_to_string(format!("/proc/{pid}/stat"));
    stat.is_ok_and(|stat| stat.rsplit_once(") ").is_some_and(|(_, rest)| !rest.starts_with('Z')))
}

/// Whether the process `pid` ends within 10 s: it is gone, or dead and not yet reaped.
fn ends(pid: &str) -> bool {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let Ok(stat) = fs::read_to_string(format!("/proc/{pid}/stat")) else {
            return true;
        };
        if stat.rsplit_once(") ").is_some_and(|(_, rest)| rest.starts_with('Z')) {
            return true;
        }
        if Instant::now() >= deadline {
            return false;
        }
        thread::park_timeout(Duration::from_millis(20));
    }
}
