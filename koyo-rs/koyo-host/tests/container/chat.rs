//! A CLI chat whose folder is in a container: `koyo cli-chat run` starts the CLI the host says
//! there, as `koyo container exec --terminal` does, in a login shell, with the environment it
//! starts here (the host's, the terminal's over it, the chat's id), and ends as it did.

use koyo_place::testing;

use super::inside::{CHAT, FROM_HOST, ID};
use super::{RECORD, Test, argv, in_terminal, strings, web};

pub(super) const TESTS: &[Test] = &[(
    "chat::a_chat_in_a_container_runs_its_cli_there_in_a_terminal_and_ends_as_it_did",
    a_chat_in_a_container_runs_its_cli_there_in_a_terminal_and_ends_as_it_did,
)];

fn a_chat_in_a_container_runs_its_cli_there_in_a_terminal_and_ends_as_it_did() {
    let web = web("container-chat");
    let cli = r#"echo "chat $KOYO_CLI_CHAT, $FROM_HOST, $KOYO_TERMINAL"; exit 4"#;
    let words = [CHAT, &web.checkout, "/bin/sh", "-c", cli];
    let terminal = ("KOYO_TERMINAL", "term_01J0000000000000000000000A");
    let (shown, status) = in_terminal(&web, &words, &[terminal], (24, 80)).ended();
    assert_eq!(shown, format!("chat {ID}, the host's, {}\r\n", terminal.1));
    assert_eq!(status, 4);

    let ran = testing::ran(&web.standin).swap_remove(0);
    assert_eq!(ran.exec.cwd, web.checkout);
    for (name, value) in [FROM_HOST, terminal, ("KOYO_CLI_CHAT", ID)] {
        assert_eq!(ran.environment.get(name).map(String::as_str), Some(value), "{name}");
    }
    let login = [RECORD, "<given>", "<record>", "/bin/bash", "-l", "-c", r#"exec "$@""#, "bash"];
    let program = ["/bin/sh", "-c", cli];
    assert_eq!(argv(&web, 0), strings(&[&["/bin/sh", "-c"][..], &login, &program].concat()));
    assert_eq!(web.standin.execs().len(), 1);
}
