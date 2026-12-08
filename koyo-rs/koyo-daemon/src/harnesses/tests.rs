use std::cmp::Ordering;
use std::path::{Path, PathBuf};
use std::process::Command;

use super::*;

/// A folder of the test's own under the target folder, empty.
fn scratch(name: &str) -> PathBuf {
    let dir = Path::new(env!("KOYO_TARGET_DIR"))
        .join("test-harnesses")
        .join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// A program at `path` that runs `script`. A process of its own writes it beside its place and
/// moves it there whole, as an installer puts a new version in place, so no test runs one still
/// open for writing.
fn program(path: &Path, script: &str) -> PathBuf {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let writes =
        r#"printf '#!/bin/sh\n%s\n' "$1" > "$2.$$" && chmod 755 "$2.$$" && mv "$2.$$" "$2""#;
    let written = Command::new("/bin/sh")
        .args(["-c", writes, "sh", script])
        .arg(path)
        .status()
        .unwrap();
    assert!(written.success(), "{} wasn't written", path.display());
    path.to_owned()
}

fn login(home: &Path, path: &str) -> Vec<(OsString, OsString)> {
    vec![
        ("HOME".into(), home.into()),
        ("PATH".into(), path.into()),
    ]
}

#[test]
fn a_harness_is_looked_for_in_koyos_setting_the_login_path_then_where_its_installer_puts_it() {
    let candidates = Harness::Claude.candidates(
        Some(Path::new("/custom/claude")),
        &login(Path::new("/Users/dev"), "/a:/b"),
    );
    assert_eq!(
        candidates,
        [
            "/custom/claude",
            "/a/claude",
            "/b/claude",
            "/Users/dev/.local/bin/claude",
            "/Users/dev/.claude/local/claude",
        ]
        .map(PathBuf::from)
    );
}

#[test]
fn a_harness_is_the_first_of_its_places_that_is_a_program_koyos_setting_first() {
    let root = scratch("found");
    let (home, data) = (root.join("home"), root.join("data"));
    std::fs::create_dir_all(data.join("agents")).unwrap();
    let on_path = root.join("bin");
    std::fs::create_dir_all(&on_path).unwrap();
    std::fs::write(on_path.join("claude"), "").unwrap();
    let path = format!("{}:{}", root.join("none").display(), on_path.display());
    let installed = [
        (Harness::Claude, ".local/bin/claude"),
        (Harness::Antigravity, ".local/bin/agy"),
        (Harness::Opencode, ".opencode/bin/opencode"),
    ];
    for (harness, place) in installed {
        assert_eq!(harness.find(&data, &login(&home, &path)), None, "{harness}");
        let installed = program(&home.join(place), "");
        assert_eq!(harness.find(&data, &login(&home, &path)), Some(installed));
    }
    let first = program(&on_path.join("agy"), "");
    assert_eq!(
        Harness::Antigravity.find(&data, &login(&home, &path)),
        Some(first)
    );
    let mine = program(&root.join("mine/agy"), "");
    let machine = data.join("agents/machine.json");
    std::fs::write(&machine, format!(r#"{{"antigravityPath":"{}"}}"#, mine.display())).unwrap();
    assert_eq!(
        Harness::Antigravity.find(&data, &login(&home, &path)),
        Some(mine)
    );
    std::fs::write(&machine, r#"{"antigravityPath":"/nowhere/agy"}"#).unwrap();
    assert_eq!(
        Harness::Antigravity.find(&data, &login(&home, &path)),
        Some(on_path.join("agy"))
    );
}

#[test]
fn a_version_is_read_again_after_the_executable_changes_and_after_a_failed_read() {
    let root = scratch("versions");
    let login = login(&root, "/usr/bin:/bin");
    let claude = program(&root.join("claude"), "exit 1");
    let mut versions = Versions::default();
    assert_eq!(versions.of(&claude, &login), None);
    program(&claude, "echo '2.1.0 (Claude Code)'");
    assert_eq!(versions.of(&claude, &login).as_deref(), Some("2.1.0"));
    let kept = Stamp::of(&claude);
    assert_eq!(versions.of(&claude, &login).as_deref(), Some("2.1.0"));
    program(&claude, "echo '2.1.4 (Claude Code)'");
    assert_ne!(Stamp::of(&claude), kept);
    assert_eq!(versions.of(&claude, &login).as_deref(), Some("2.1.4"));
    std::fs::remove_file(&claude).unwrap();
    assert_eq!(versions.of(&claude, &login), None);
}

#[test]
fn a_version_is_the_first_number_of_three_parts_a_program_prints() {
    for (printed, version) in [
        ("2.1.3 (Claude Code)\n", Some("2.1.3")),
        ("opencode v1.0.150-beta.2 darwin\n", Some("1.0.150-beta.2")),
        ("agy 1.5 build 1.5.16\n", Some("1.5.16")),
        ("12.30.4", Some("12.30.4")),
        ("nightly\n", Some("nightly")),
        ("  \n", None),
    ] {
        assert_eq!(version_in(printed).as_deref(), version, "{printed:?}");
    }
}

#[test]
fn versions_are_ordered_by_their_numbers_a_pre_release_before_its_release() {
    assert_eq!(compare("2.1.10", "2.1.9"), Some(Ordering::Greater));
    assert_eq!(compare("2.1.3", "2.1.3"), Some(Ordering::Equal));
    assert_eq!(compare("1.0.0-beta.1", "1.0.0"), Some(Ordering::Less));
    assert_eq!(compare("nightly", "1.0.0"), None);
    assert_eq!(newest(["0.9.1", "nightly", "0.10.0", "0.9.9"]), Some("0.10.0"));
    assert_eq!(newest(["nightly"]), None);
}

#[test]
fn a_record_names_its_device_and_harness_and_says_what_it_has() {
    let name = record::name(&"d1", Harness::Opencode);
    assert_eq!(name, "d1/opencode");
    assert_eq!(record::named(&name), Some(("d1", Harness::Opencode)));
    assert_eq!(record::named("d1/codex"), None);
    let had = record::Had {
        installed: Some(record::Installed {
            version: Some("2.1.0".into()),
        }),
        bringing: Some(record::Bringing::Needs {
            to: "2.1.3".into(),
            program: "npm".into(),
        }),
    };
    assert_eq!(record::Had::of(&had.value()), Some(had.clone()));
    assert_eq!(had.version(), Some("2.1.0"));
    assert_eq!(
        String::from_utf8(had.value()).unwrap(),
        r#"{"installed":{"version":"2.1.0"},"bringing":{"state":"needs","to":"2.1.3","program":"npm"}}"#
    );
}
