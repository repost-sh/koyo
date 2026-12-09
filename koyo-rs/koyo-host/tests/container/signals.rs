//! A signal the command is sent goes on to its program by name, as a second exec that reads
//! the program's pid record: to a piped program's process group, as the agent host stops a
//! harness; to the foreground job of a terminal's, the shell left running, as the terminal daemon
//! signals a terminal. A shell whose job an interrupt ended drops the rest of its line, as it
//! does for a typed Ctrl-C, so the job's status is asked at its next prompt.

use super::{Heard, Test, argv, in_terminal, piped, signal, strings, web, within};

const GROUP: &str = r#"read -r p <"$1" && kill -s "$0" -- "-$p""#;
const FOREGROUND: &str = concat!(
    r#"read -r p <"$1" && read -r s <"/proc/$p/stat" && "#,
    r#"set -- ${s##*) } && kill -s "$0" -- "-$6""#,
);

pub(super) const TESTS: &[Test] = &[
    (
        "signals::term_reaches_a_piped_programs_process_group_by_name",
        term_reaches_a_piped_programs_process_group_by_name,
    ),
    (
        "signals::int_reaches_the_foreground_job_of_a_terminals_program_by_name",
        int_reaches_the_foreground_job_of_a_terminals_program_by_name,
    ),
];

fn term_reaches_a_piped_programs_process_group_by_name() {
    let web = web("container-signal-piped");
    let program =
        r#"trap 'echo caught' TERM; sh -c 'echo ready; exec sleep 30'; echo "child ended $?""#;
    let words = ["exec", "--plain", "--cwd", &web.checkout, "--", "/bin/sh", "-c", program];
    let mut child = piped(&web, &words, &[]);
    drop(child.stdin.take());
    let mut stdout = Heard::from(child.stdout.take().unwrap());
    let mut stderr = Heard::from(child.stderr.take().unwrap());
    stdout.until("ready\n");
    signal(child.id(), libc::SIGTERM);
    assert_eq!(stdout.rest(), b"caught\nchild ended 143\n");
    stderr.rest();
    let status = within("the command's end", move || child.wait().unwrap());
    assert_eq!(status.code(), Some(0));

    assert_eq!(argv(&web, 1), strings(&["/bin/sh", "-c", GROUP, "TERM", "<record>"]));
    assert_eq!(web.standin.execs()[1].argv[4], web.standin.execs()[0].argv[6]);
}

fn int_reaches_the_foreground_job_of_a_terminals_program_by_name() {
    let web = web("container-signal-terminal");
    let words = ["exec", "--terminal", "--plain", "--cwd", &web.checkout, "--", "/bin/sh", "-i"];
    let mut terminal = in_terminal(&web, &words, &[], (24, 80));
    terminal.type_keys("sh -c 'echo \"sta\"\"rted\"; exec sleep 30'\n");
    terminal.screen.until("started\r\n");
    signal(terminal.pid(), libc::SIGINT);
    terminal.screen.until("$ ");
    terminal.type_keys("echo \"ended $?\"\n");
    terminal.screen.until("ended 130\r\n");
    terminal.type_keys("exit 5\n");
    let (_, status) = terminal.ended();
    assert_eq!(status, 5);

    assert_eq!(argv(&web, 1), strings(&["/bin/sh", "-c", FOREGROUND, "INT", "<record>"]));
    assert_eq!(web.standin.execs()[1].argv[4], web.standin.execs()[0].argv[4]);
}
