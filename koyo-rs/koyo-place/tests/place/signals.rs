//! A signal, by name, as a second exec that reads the first's pid record: to the foreground job
//! of a terminal's, the shell left running; to a piped exec's own process group.

use std::io::Write as _;

use koyo_place::{Config, Exec, Piped, Shell, Size, Terminal};

use super::{read_to_end, read_until, strings, web};

const FOREGROUND: &str = concat!(
    r#"read -r p <"$1" && read -r s <"/proc/$p/stat" && "#,
    r#"set -- ${s##*) } && kill -s "$0" -- "-$6""#,
);
const GROUP: &str = r#"read -r p <"$1" && kill -s "$0" -- "-$p""#;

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
    let record = &execs[0].argv[3];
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
    let record = &execs[0].argv[5];
    assert_eq!(execs[1].argv, strings(&["/bin/sh", "-c", GROUP, "TERM", record]));
}
