//! A program in a terminal of its own in the container, as the terminal daemon runs one through
//! the command in its own terminal: it starts this terminal's size, its screen shows here, this
//! terminal's keys reach it, a resize of this terminal reaches its, and the command ends as it
//! did.

use super::{RECORD, Test, argv, in_terminal, strings, web};

pub(super) const TESTS: &[Test] = &[
    (
        "terminal::a_program_starts_this_terminals_size_shows_here_and_ends_as_it_did",
        a_program_starts_this_terminals_size_shows_here_and_ends_as_it_did,
    ),
    (
        "terminal::a_resize_of_this_terminal_reaches_the_programs",
        a_resize_of_this_terminal_reaches_the_programs,
    ),
];

fn a_program_starts_this_terminals_size_shows_here_and_ends_as_it_did() {
    let web = web("container-terminal");
    let program = r#"echo "in $PWD"; stty size; exit 4"#;
    let words = ["exec", "--terminal", "--plain", "--cwd", &web.checkout, "--", "/bin/sh", "-c"];
    let words = [&words[..], &[program]].concat();
    let terminal = in_terminal(&web, &words, &[], (30, 100));
    let (shown, status) = terminal.ended();
    assert_eq!(shown, format!("in {}\r\n30 100\r\n", web.checkout));
    assert_eq!(status, 4);

    assert_eq!(web.standin.execs()[0].cwd, web.checkout);
    let plain = ["/bin/sh", "-c", RECORD, "<given>", "<record>", "/bin/sh", "-c", program];
    assert_eq!(argv(&web, 0), strings(&plain));
}

fn a_resize_of_this_terminal_reaches_the_programs() {
    let web = web("container-terminal-resize");
    let program = "stty size; read line; stty size";
    let words = ["exec", "--terminal", "--plain", "--cwd", &web.checkout, "--", "/bin/sh", "-c"];
    let words = [&words[..], &[program]].concat();
    let mut terminal = in_terminal(&web, &words, &[], (24, 80));
    terminal.screen.until("24 80\r\n");
    terminal.resize((30, 100));
    web.standin.wait_for("resized 100x30");
    terminal.type_keys("\n");
    assert_eq!(terminal.screen.until("30 100\r\n"), "\r\n30 100\r\n");
    let (rest, status) = terminal.ended();
    assert_eq!((rest.as_str(), status), ("", 0));
}
