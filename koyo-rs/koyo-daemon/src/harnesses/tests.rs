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

/// Where `harness` is found on the machine of `data`, which is `role`, its login `login`.
fn found(harness: Harness, data: &Path, role: Role<'_>, login: &[(OsString, OsString)]) -> Option<PathBuf> {
    let lookup = find(harness, data, role, login, &mut Versions::default());
    lookup.found.map(|found| found.executable)
}

#[test]
fn a_harness_is_looked_for_in_koyos_setting_the_login_path_then_where_its_installer_puts_it() {
    let candidates = candidates(
        Harness::Claude,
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
fn a_relative_home_in_the_login_environment_has_no_place_a_harness_is_looked_for_in() {
    let candidates = candidates(Harness::Claude, None, &login(Path::new("relative/home"), "/a"));
    assert_eq!(candidates, [PathBuf::from("/a/claude")]);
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
        (Harness::Grok, ".local/bin/grok"),
        (Harness::Opencode, ".opencode/bin/opencode"),
    ];
    for (harness, place) in installed {
        assert_eq!(found(harness, &data, Role::Main, &login(&home, &path)), None, "{harness}");
        let installed = program(&home.join(place), "");
        assert_eq!(found(harness, &data, Role::Main, &login(&home, &path)), Some(installed));
    }
    let first = program(&on_path.join("agy"), "");
    assert_eq!(
        found(Harness::Antigravity, &data, Role::Main, &login(&home, &path)),
        Some(first)
    );
    let mine = program(&root.join("mine/agy"), "");
    let machine = data.join("agents/machine.json");
    std::fs::write(&machine, format!(r#"{{"antigravityPath":"{}"}}"#, mine.display())).unwrap();
    assert_eq!(
        found(Harness::Antigravity, &data, Role::Main, &login(&home, &path)),
        Some(mine)
    );
    std::fs::write(&machine, r#"{"antigravityPath":"/nowhere/agy"}"#).unwrap();
    assert_eq!(
        found(Harness::Antigravity, &data, Role::Main, &login(&home, &path)),
        Some(on_path.join("agy"))
    );
}

#[test]
fn on_a_host_a_harness_is_koyos_copy_and_nothing_of_the_persons() {
    let root = scratch("host");
    let (home, data) = (root.join("home"), root.join("data"));
    let on_path = root.join("bin");
    let path = on_path.display().to_string();
    let theirs = [
        program(&on_path.join("claude"), "echo '2.0.0 (Claude Code)'"),
        program(&home.join(".local/bin/claude"), "echo '2.0.1 (Claude Code)'"),
        program(&home.join(".opencode/bin/opencode"), "echo 1.0.0"),
        program(&on_path.join("gemini"), "echo 0.20.0"),
        program(&on_path.join("agy"), "echo 'agy 1.2.0'"),
        program(&on_path.join("grok"), "echo 'grok 2.0.31'"),
    ];
    let mine = program(&root.join("mine/claude"), "echo '2.0.2 (Claude Code)'");
    std::fs::create_dir_all(data.join("agents")).unwrap();
    let machine = format!(r#"{{"claudePath":"{}"}}"#, mine.display());
    std::fs::write(data.join("agents/machine.json"), machine).unwrap();
    let login = login(&home, &path);
    let copies = Copies::in_data(&data);
    let environment = copies.given().over(&login);
    let host = Role::Host {
        environment: &environment,
    };
    for harness in Harness::ALL {
        assert!(found(harness, &data, Role::Main, &login).is_some(), "{harness}");
        assert_eq!(found(harness, &data, host, &login), None, "{harness}");
    }

    let copy = program(
        &data.join("harnesses/.local/bin/claude"),
        r#"echo "2.1.3 (Claude Code) $CLAUDE_CONFIG_DIR $DISABLE_AUTOUPDATER""#,
    );
    let mut versions = Versions::default();
    let looked = find(Harness::Claude, &data, host, &login, &mut versions);
    let config = data.join("harnesses/.claude");
    assert_eq!(
        looked,
        Lookup {
            found: Some(Found {
                executable: copy.clone(),
                version: Some("2.1.3".to_owned()),
            }),
            sought: vec![copy.clone()],
        }
    );
    let said = Command::new(&copy)
        .env_clear()
        .envs(environment.iter().cloned())
        .output()
        .unwrap();
    let said = String::from_utf8(said.stdout).unwrap();
    assert_eq!(said, format!("2.1.3 (Claude Code) {} 1\n", config.display()));
    for harness in [Harness::Antigravity, Harness::Gemini, Harness::Grok] {
        let sought = find(harness, &data, host, &login, &mut versions).sought;
        assert_eq!(sought, Vec::<PathBuf>::new());
    }
    for path in theirs.iter().chain([&mine]) {
        assert!(path.exists(), "{} went", path.display());
    }
}

#[test]
fn a_copy_runs_with_its_programs_first_its_own_folder_and_no_update_and_installs_in_the_folder() {
    let copies = Copies::in_data(Path::new("/d"));
    let login: Vec<(OsString, OsString)> = vec![
        ("HOME".into(), "/home/ana".into()),
        ("PATH".into(), "/usr/bin:/bin".into()),
        ("CLAUDE_CONFIG_DIR".into(), "/home/ana/.claude-work".into()),
        ("XDG_DATA_HOME".into(), "/home/ana/.data".into()),
    ];
    let get = |environment: &[(OsString, OsString)], name: &str| {
        let values: Vec<&OsString> = (environment.iter())
            .filter(|(key, _)| key == name)
            .map(|(_, value)| value)
            .collect();
        assert!(values.len() <= 1, "{name} is set twice");
        values.first().map(|value| value.to_string_lossy().into_owned())
    };
    let running = copies.given().over(&login);
    for (name, value) in [
        ("PATH", Some("/d/harnesses/.local/bin:/d/harnesses/.opencode/bin:/usr/bin:/bin")),
        ("HOME", Some("/home/ana")),
        ("CLAUDE_CONFIG_DIR", Some("/d/harnesses/.claude")),
        ("DISABLE_AUTOUPDATER", Some("1")),
        ("OPENCODE_CONFIG_DIR", Some("/d/harnesses/.config/opencode")),
        ("OPENCODE_DB", Some("/d/harnesses/.local/share/opencode/opencode.db")),
        ("OPENCODE_DISABLE_AUTOUPDATE", Some("1")),
        ("XDG_DATA_HOME", Some("/home/ana/.data")),
    ] {
        assert_eq!(get(&running, name).as_deref(), value, "{name}");
    }
    let installing = copies.installing(&login);
    for (name, value) in [
        ("PATH", Some("/usr/bin:/bin")),
        ("HOME", Some("/d/harnesses")),
        ("CLAUDE_CONFIG_DIR", Some("/d/harnesses/.claude")),
        ("XDG_DATA_HOME", None),
    ] {
        assert_eq!(get(&installing, name).as_deref(), value, "{name}");
    }
}

#[test]
fn copies_at_a_container_s_home_keep_their_configuration_there() {
    let vars = Copies::at("/home/koyo").given().vars;
    assert_eq!(vars["CLAUDE_CONFIG_DIR"], "/home/koyo/.claude");
    assert_eq!(vars["OPENCODE_CONFIG_DIR"], "/home/koyo/.config/opencode");
    assert_eq!(vars["OPENCODE_DB"], "/home/koyo/.local/share/opencode/opencode.db");
    assert_eq!(vars["DISABLE_AUTOUPDATER"], "1");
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
            program: "curl".into(),
        }),
    };
    assert_eq!(record::Had::of(&had.value()), Some(had.clone()));
    assert_eq!(had.version(), Some("2.1.0"));
    assert_eq!(
        String::from_utf8(had.value()).unwrap(),
        r#"{"installed":{"version":"2.1.0"},"bringing":{"state":"needs","to":"2.1.3","program":"curl"}}"#
    );
}
