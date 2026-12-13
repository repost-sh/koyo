//! A piped program in the container, as the agent host runs a chat's harness through the
//! command: this input reaches it and ends as this one does, its output and error output come
//! here apart, and the command ends with its status, 127 for a program the container hasn't.
//! Its environment is the file the command is named, whole, given through a file its first step
//! reads, and none of it is on a command line.

use koyo_place::container_exec::Given;
use koyo_place::{Config, testing};

use super::{RECORD, Test, argv, environment_file, piped, ran, strings, web};

pub(super) const TESTS: &[Test] = &[
    (
        "piped::a_program_reads_this_input_writes_both_outputs_here_and_ends_with_its_status",
        a_program_reads_this_input_writes_both_outputs_here_and_ends_with_its_status,
    ),
    (
        "piped::a_program_the_container_hasnt_ends_127",
        a_program_the_container_hasnt_ends_127,
    ),
    (
        "piped::the_environment_arrives_whole_and_none_of_it_on_a_command_line",
        the_environment_arrives_whole_and_none_of_it_on_a_command_line,
    ),
];

fn a_program_reads_this_input_writes_both_outputs_here_and_ends_with_its_status() {
    let web = web("container-piped");
    let program = r#"while read -r line; do echo "got $line"; done; echo oops >&2; exit 3"#;
    let words = ["exec", "--plain", "--cwd", &web.checkout, "--", "/bin/sh", "-c", program];
    let (out, err, status) = ran(piped(&web, &words, &[]), "one\ntwo\n");
    assert_eq!((out.as_str(), err.as_str()), ("got one\ngot two\n", "oops\n"));
    assert_eq!(status.code(), Some(3));

    assert_eq!(web.standin.execs()[0].cwd, web.checkout);
    let plain = ["/usr/bin/setsid", "-w", "/bin/sh", "-c", RECORD, "<given>", "<record>"];
    assert_eq!(argv(&web, 0), strings(&[&plain[..], &["/bin/sh", "-c", program]].concat()));
}

fn a_program_the_container_hasnt_ends_127() {
    let web = web("container-piped-missing");
    let file = environment_file(&web, &[("PATH", "/usr/bin:/bin")]);
    let path = file.path().to_str().unwrap();
    let program = ["koyo-no-such-program", "--version"];
    let words = [&["exec", "--environment", path, "--cwd", &web.checkout, "--"][..], &program].concat();
    let (out, err, status) = ran(piped(&web, &words, &[]), "");
    assert_eq!(out, "");
    assert!(err.contains("koyo-no-such-program"), "{err}");
    assert_eq!(status.code(), Some(127));
}

fn the_environment_arrives_whole_and_none_of_it_on_a_command_line() {
    let web = web("container-piped-environment");
    let given = [
        ("PATH", "/usr/bin:/bin"),
        ("CLAUDE_CODE_OAUTH_TOKEN", "sk-ant-oat01-koyo-test-token"),
        ("KOYO_GIVEN", "two words, and 'quotes'"),
        ("HOME", "/root/of/the/server"),
    ];
    let file: Given = environment_file(&web, &given);
    let path = file.path().to_str().unwrap();
    let words = ["exec", "--plain", "--environment", path, "--cwd", &web.checkout, "--", "/usr/bin/env"];
    let (out, _, status) = ran(piped(&web, &words, &[]), "");
    assert_eq!(status.code(), Some(0));
    assert!(out.contains("CLAUDE_CODE_OAUTH_TOKEN=sk-ant-oat01-koyo-test-token\n"), "{out}");

    let home = web.layout.home.as_str();
    let mut expected: Config = given.into_iter().map(owned).collect();
    expected.extend([("HOME", home), ("USER", "koyo"), ("LOGNAME", "koyo")].map(owned));
    let exec = testing::ran(&web.standin).swap_remove(0);
    assert_eq!((exec.exec.environment, exec.environment), (Config::new(), expected));
    let values: Vec<&str> = given.iter().map(|(_, value)| *value).collect();
    web.standin.assert_nothing_on_a_command_line(&values);
}

fn owned((name, value): (&str, &str)) -> (String, String) {
    (name.to_owned(), value.to_owned())
}
