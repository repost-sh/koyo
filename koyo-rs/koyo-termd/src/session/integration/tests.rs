use std::collections::BTreeMap;
use std::path::PathBuf;

use super::*;

const BASH_3: BashVersion = BashVersion { major: 3, minor: 2 };
const BASH_5: BashVersion = BashVersion { major: 5, minor: 2 };

/// A resources folder with Ghostty's bash script in it, as the engine writes it.
fn resources() -> PathBuf {
    let dir = Path::new(env!("KOYO_TARGET_DIR")).join("test-integration");
    let bash = dir.join("shell-integration").join("bash");
    std::fs::create_dir_all(&bash).unwrap();
    std::fs::write(bash.join("ghostty.bash"), "").unwrap();
    dir
}

fn injected(argv: &[&str], env: &[(&str, &str)], version: BashVersion) -> Injection {
    let argv: Vec<String> = argv.iter().map(|arg| (*arg).to_owned()).collect();
    let env: BTreeMap<String, String> = (env.iter())
        .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
        .collect();
    inject(
        &argv,
        &resources(),
        |key| env.get(key).cloned(),
        |_, script| version.integrates() && script.is_file(),
    )
}

fn variables(injection: &Injection) -> BTreeMap<&str, &str> {
    (injection.env.iter())
        .map(|(key, value)| (key.as_str(), value.as_str()))
        .collect()
}

#[test]
fn zsh_starts_from_ghosttys_folder_and_keeps_the_persons_own() {
    let plain = injected(&["/bin/zsh", "--login"], &[], BASH_5);
    let res = resources();
    assert_eq!(plain.argv, None);
    let zdotdir = res.join("shell-integration/zsh");
    assert_eq!(variables(&plain).get("ZDOTDIR"), zdotdir.to_str().as_ref());
    assert!(
        !variables(&plain).contains_key("GHOSTTY_ZSH_ZDOTDIR"),
        "unset stays unset: zsh reads HOME"
    );
    let own = injected(&["-zsh"], &[("ZDOTDIR", "/me/.config/zsh")], BASH_5);
    assert_eq!(
        variables(&own).get("GHOSTTY_ZSH_ZDOTDIR"),
        Some(&"/me/.config/zsh")
    );
}

#[test]
fn fish_finds_the_scripts_first_among_its_data_folders() {
    let scripts = resources().join("shell-integration");
    let scripts = scripts.to_str().unwrap();
    let plain = injected(&["/opt/homebrew/bin/fish"], &[], BASH_5);
    assert_eq!(
        variables(&plain).get("XDG_DATA_DIRS").copied(),
        Some(format!("{scripts}:/usr/local/share:/usr/share").as_str())
    );
    let own = injected(&["fish"], &[("XDG_DATA_DIRS", "/a:/b")], BASH_5);
    assert_eq!(
        variables(&own).get("XDG_DATA_DIRS").copied(),
        Some(format!("{scripts}:/a:/b").as_str())
    );
    assert_eq!(
        variables(&own).get("GHOSTTY_SHELL_INTEGRATION_XDG_DIR"),
        Some(&scripts)
    );
}

#[test]
fn other_programs_and_a_terminal_that_says_off_are_left_alone() {
    assert_eq!(
        injected(&["/usr/bin/vim"], &[], BASH_5),
        Injection::default()
    );
    let off = [("KOYO_SHELL_INTEGRATION", "off")];
    assert_eq!(injected(&["/bin/zsh"], &off, BASH_5), Injection::default());
    assert_eq!(injected(&["/bin/bash"], &off, BASH_5), Injection::default());
    assert_eq!(injected(&[], &[], BASH_5), Injection::default());
}

#[test]
fn bashs_version_reads_from_what_it_prints_and_decides_the_injection() {
    let macos = "GNU bash, version 3.2.57(1)-release (arm64-apple-darwin25)\nCopyright (C) 2007";
    assert_eq!(BashVersion::parse(macos), Some(BASH_3));
    let linux = "GNU bash, version 5.2.21(1)-release (x86_64-pc-linux-gnu)";
    assert_eq!(BashVersion::parse(linux), Some(BASH_5));
    assert_eq!(BashVersion::parse("not bash"), None);
    assert!(!BashVersion { major: 4, minor: 3 }.integrates());
    assert!(BashVersion { major: 4, minor: 4 }.integrates());
    assert!(!BASH_3.integrates());

    assert_eq!(
        injected(&["/bin/bash", "--login"], &[], BASH_3),
        Injection::default(),
        "macOS's bash is left alone"
    );
    let unknown = inject(&["/bin/bash".to_owned()], &resources(), |_| None, |_, _| false);
    assert_eq!(
        unknown,
        Injection::default(),
        "a bash that doesn't run the script is too"
    );
}

#[test]
fn a_login_bash_starts_in_posix_mode_and_its_script_reads_the_profile() {
    let home = [("HOME", "/home/me")];
    let login = injected(&["/usr/bin/bash", "--login"], &home, BASH_5);
    assert_eq!(
        login.argv.as_deref(),
        Some(
            &[
                "/usr/bin/bash".to_owned(),
                "--posix".into(),
                "--login".into()
            ][..]
        )
    );
    let script = resources().join("shell-integration/bash/ghostty.bash");
    let expected = BTreeMap::from([
        ("ENV", script.to_str().unwrap()),
        ("GHOSTTY_BASH_INJECT", "1"),
        ("HISTFILE", "/home/me/.bash_history"),
        ("GHOSTTY_BASH_UNEXPORT_HISTFILE", "1"),
    ]);
    assert_eq!(variables(&login), expected);
}

#[test]
fn bashs_own_flags_go_to_the_script_and_what_ghostty_leaves_alone_is_left() {
    let kept = [("ENV", "/me/.env"), ("HISTFILE", "/me/.hist")];
    let flags = injected(
        &["bash", "--norc", "--noprofile", "--rcfile", "/me/rc", "-i"],
        &kept,
        BASH_5,
    );
    assert_eq!(
        flags.argv.as_deref(),
        Some(&["bash".to_owned(), "--posix".into(), "-i".into()][..])
    );
    let env = variables(&flags);
    assert_eq!(
        env.get("GHOSTTY_BASH_INJECT"),
        Some(&"1 --norc --noprofile")
    );
    assert_eq!(env.get("GHOSTTY_BASH_RCFILE"), Some(&"/me/rc"));
    assert_eq!(env.get("GHOSTTY_BASH_ENV"), Some(&"/me/.env"));
    assert!(!env.contains_key("HISTFILE"), "the person's own is kept");

    let rest = injected(&["bash", "--", "-c", "x"], &[], BASH_5);
    assert_eq!(
        rest.argv.as_deref(),
        Some(
            &[
                "bash".to_owned(),
                "--posix".into(),
                "--".into(),
                "-c".into(),
                "x".into()
            ][..]
        )
    );
    for argv in [
        &["bash", "-lc", "pnpm dev"][..],
        &["bash", "-c", "x"],
        &["bash", "--posix"],
    ] {
        assert_eq!(
            injected(argv, &[], BASH_5),
            Injection::default(),
            "{argv:?}"
        );
    }
}
