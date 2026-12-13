//! What the program in the container is given to run with: the file the command is named,
//! whole, and nothing of the command's own environment, which is this machine's; the file gone
//! once the command took it, and none of it on a command line.

use koyo_place::{Config, testing};

use super::{Test, environment_file, in_terminal, web};

pub(super) const TESTS: &[Test] = &[(
    "given::the_program_gets_the_files_environment_and_nothing_of_the_commands_own",
    the_program_gets_the_files_environment_and_nothing_of_the_commands_own,
)];

fn the_program_gets_the_files_environment_and_nothing_of_the_commands_own() {
    let web = web("container-given");
    let given = [
        ("CLAUDE_CODE_OAUTH_TOKEN", "sk-ant-oat01-koyo-test-token"),
        ("KOYO_GIVEN", "two words, and 'quotes'"),
    ];
    let file = environment_file(&web, &given);
    let path = file.path().to_str().unwrap().to_owned();
    let program = r#"echo "[$KOYO_GIVEN] [$OF_THE_COMMAND]""#;
    let words = ["exec", "--terminal", "--plain", "--environment", &path, "--cwd", &web.checkout];
    let words = [&words[..], &["--", "/bin/sh", "-c", program]].concat();
    let own = [("OF_THE_COMMAND", "this machine's")];
    let (shown, status) = in_terminal(&web, &words, &own, (24, 80)).ended();
    assert_eq!(shown, "[two words, and 'quotes'] []\r\n");
    assert_eq!(status, 0);
    assert!(!file.path().exists(), "the command left its environment's file");

    let owned = |(name, value): (&str, &str)| (name.to_owned(), value.to_owned());
    let mut expected: Config = given.into_iter().map(owned).collect();
    let home = web.layout.home.as_str();
    expected.extend([("HOME", home), ("USER", "koyo"), ("LOGNAME", "koyo")].map(owned));
    let exec = testing::ran(&web.standin).swap_remove(0);
    assert_eq!((exec.exec.environment, exec.environment), (Config::new(), expected));
    let values: Vec<&str> = given.iter().map(|(_, value)| *value).collect();
    web.standin.assert_nothing_on_a_command_line(&values);
}
