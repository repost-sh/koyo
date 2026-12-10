//! The app's theme reaches the programs: a terminal opened after it's said starts with it in
//! `COLORFGBG`, and its engine answers a program asking whether the theme is light or dark. A
//! program started again in its terminal starts in the theme the terminal follows.

use koyo_term_control::{ClientKind, RequestBody, Status, Theme};

use super::{StopOnDrop, connect, test_dir, wait_until};

const LIGHT: Theme = Theme {
    foreground: [20, 20, 22],
    background: [250, 250, 250],
    dark: false,
};

#[test]
fn a_program_is_told_the_apps_theme() {
    let dir = test_dir("theme");
    let _stop = StopOnDrop(dir.clone());
    let client = connect(&dir, ClientKind::App);
    client
        .connection
        .request(RequestBody::Theme(LIGHT))
        .unwrap();
    let script = [
        r#"echo "fgbg=$COLORFGBG""#,
        "stty -echo -icanon min 1 time 0",
        r"printf '\033[?996n'",
        "reply=$(dd bs=1 count=9 2>/dev/null)",
        r#"printf 'scheme=%s\n' "${reply#?}""#,
    ]
    .join("; ");
    let cwd = dir.root().parent().unwrap().to_path_buf();
    let (terminal, _) = client.open("theme", &cwd, &["/bin/sh", "-c", &script], false);
    let screen = || client.screen(&terminal.handle).lines.join("\n");
    wait_until("the program's answer", || screen().contains("scheme="));
    let shown = screen();
    assert!(shown.contains("fgbg=0;15"), "{shown}");
    assert!(shown.contains("scheme=[?997;2n"), "{shown}");
}

/// A program started again in its terminal, which kept it after it ended, starts in the theme
/// the terminal follows, whoever asks: here its opener's, light, though a client whose theme is
/// dark asks for it again.
#[test]
fn a_program_started_again_is_told_its_terminals_theme() {
    let dir = test_dir("theme-again");
    let _stop = StopOnDrop(dir.clone());
    let opener = connect(&dir, ClientKind::App);
    opener
        .connection
        .request(RequestBody::Theme(LIGHT))
        .unwrap();
    let cwd = dir.root().parent().unwrap().to_path_buf();
    let says = ["/bin/sh", "-c", r#"echo "fgbg=$COLORFGBG""#];
    let (terminal, _) = opener.open("again", &cwd, &says, false);
    wait_until("the program to end", || {
        opener.record(&terminal.handle).status == Status::Exited
    });
    let asking = connect(&dir, ClientKind::App);
    let dark = Theme {
        dark: true,
        ..LIGHT
    };
    asking.connection.request(RequestBody::Theme(dark)).unwrap();
    let (again, existed) = asking.open("again", &cwd, &says, true);
    assert_eq!((existed, again.incarnation), (true, 2));
    let lines = || opener.screen(&terminal.handle).lines;
    wait_until("the program to say its theme again", || {
        lines().iter().filter(|line| line.starts_with("fgbg=")).count() == 2
    });
    let said: Vec<String> = (lines().into_iter())
        .filter(|line| line.starts_with("fgbg="))
        .collect();
    assert_eq!(said, ["fgbg=0;15", "fgbg=0;15"]);
}
