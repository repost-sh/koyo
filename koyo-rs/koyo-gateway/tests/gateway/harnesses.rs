//! The harnesses' files across gateways (`docs/hosts.md` 5.2), each gateway told `--harnesses`
//! and run on a home of its own under its folder: a skill added on one device appears on the
//! other, changed there comes back, removed is removed with the folder it leaves empty; a
//! removal made while the other was stopped holds when it returns, and of a file changed on
//! both sides meanwhile the later change wins; `mcpServers` reaches the other's global config
//! with every other key of it untouched; a linked skill is carried and a change from another
//! device written through the link; a script arrives executable; the folders are where the
//! login shell says; thousands of files sync at once; and nothing off the list is carried.

use std::fs;
use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant, SystemTime};

use koyo_gateway_control::{Kind, Record, Sha256};
use serde_json::{Value, json};

use super::{Host, wait_until};

/// Claude Code's global config in a device's home: in its `CLAUDE_CONFIG_DIR`, which is set.
const GLOBAL_CONFIG: &str = ".claude/.claude.json";

/// A device: a gateway keeping the harnesses' files of a home of its own.
struct Device {
    host: Host,
    home: PathBuf,
}

impl Device {
    /// A device whose gateway isn't started yet, its home made.
    fn new(name: &'static str) -> Device {
        let host = Host::new(name);
        let home = host.home();
        fs::create_dir_all(&home).unwrap();
        Device { host, home }
    }

    fn start(name: &'static str) -> Device {
        let device = Device::new(name);
        device.launch(0);
        device
    }

    /// Starts its gateway, keeping the harnesses' files, on `port`, or one the system picks
    /// for 0.
    fn launch(&self, port: u16) {
        let mut command = Command::new(env!("CARGO_BIN_EXE_koyo-gateway"));
        command.arg("--harnesses");
        self.host.launch_with(command, port);
    }

    fn at(&self, path: &str) -> PathBuf {
        self.home.join(path)
    }

    fn records(&self) -> Vec<Record> {
        let kind: Kind = "file".parse().unwrap();
        self.host.client().records(kind).unwrap()
    }

    /// The names of the files' records its gateway holds.
    fn recorded(&self) -> Vec<String> {
        (self.records().into_iter())
            .map(|record| record.key().name.as_str().to_owned())
            .collect()
    }

    /// Whether the record of `name` it holds names `text`.
    fn records_as(&self, name: &str, text: &str) -> bool {
        (self.records().into_iter()).any(|record| {
            record.key().name.as_str() == name
                && record.value().contents() == Some(Sha256::of(text.as_bytes()))
        })
    }
}

/// `one` and `other` in one pool, linked.
fn paired(one: &Device, other: &Device) {
    other.host.join(&one.host);
    one.host.linked(&other.host);
}

fn put(path: &Path, text: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

fn read(path: &Path) -> Option<String> {
    fs::read_to_string(path).ok()
}

/// Sets `path`'s modification time to `at`.
fn modified(path: &Path, at: SystemTime) {
    let file = fs::OpenOptions::new().write(true).open(path).unwrap();
    file.set_modified(at).unwrap();
}

fn holds(path: &Path, text: &str) -> bool {
    read(path).as_deref() == Some(text)
}

fn global_config(device: &Device) -> Value {
    serde_json::from_str(&read(&device.at(GLOBAL_CONFIG)).unwrap_or_default()).unwrap_or_default()
}

#[test]
fn a_skill_added_changed_and_removed_on_one_device_is_so_on_the_other() {
    let (alpha, beta) = (Device::start("alpha"), Device::start("beta"));
    paired(&alpha, &beta);
    let skill = ".claude/skills/x/SKILL.md";
    let script = ".claude/skills/x/scripts/run.sh";
    put(&alpha.at(skill), "---\nname: x\n---\none\n");
    put(&alpha.at(script), "echo x\n");
    wait_until("beta has the skill", || {
        holds(&beta.at(skill), "---\nname: x\n---\none\n") && holds(&beta.at(script), "echo x\n")
    });

    put(&beta.at(skill), "---\nname: x\n---\ntwo\n");
    wait_until("alpha has beta's change", || {
        holds(&alpha.at(skill), "---\nname: x\n---\ntwo\n")
    });

    fs::remove_dir_all(alpha.at(".claude/skills/x")).unwrap();
    wait_until("beta's skill is gone, its folder with it", || {
        !beta.at(".claude/skills/x").exists()
    });
    assert!(beta.at(".claude/skills").is_dir(), "the listed folder went too");
}

#[test]
fn a_removal_and_a_later_change_made_while_a_device_was_stopped_hold_when_it_returns() {
    let (alpha, beta) = (Device::start("alpha"), Device::start("beta"));
    paired(&alpha, &beta);
    let (gone, later, earlier) = (
        ".claude/skills/gone/SKILL.md",
        ".claude/skills/later/SKILL.md",
        ".claude/settings.json",
    );
    for path in [gone, later, earlier] {
        put(&alpha.at(path), "first");
    }
    wait_until("beta has alpha's files", || {
        [gone, later, earlier].iter().all(|path| holds(&beta.at(path), "first"))
    });

    let port = beta.host.address().port();
    beta.host.stop();
    put(&alpha.at(later), "alpha's, earlier");
    put(&alpha.at(earlier), "alpha's, later");
    fs::remove_dir_all(beta.at(".claude/skills/gone")).unwrap();
    put(&beta.at(later), "beta's, later");
    modified(&beta.at(later), SystemTime::now() + Duration::from_secs(60));
    put(&beta.at(earlier), "beta's, earlier");
    modified(&beta.at(earlier), SystemTime::now() - Duration::from_secs(3600));
    wait_until("alpha recorded its changes", || {
        alpha.records_as("claude/skills/later/SKILL.md", "alpha's, earlier")
            && alpha.records_as("claude/settings.json", "alpha's, later")
    });
    beta.launch(port);
    beta.host.linked(&alpha.host);

    wait_until("the removal made while away holds on alpha", || {
        !alpha.at(".claude/skills/gone").exists()
    });
    wait_until("beta's later change wins on alpha", || {
        holds(&alpha.at(later), "beta's, later")
    });
    wait_until("alpha's later change wins on beta", || {
        holds(&beta.at(earlier), "alpha's, later")
    });
    assert!(holds(&beta.at(later), "beta's, later"));
    assert!(holds(&alpha.at(earlier), "alpha's, later"));
    assert!(!beta.at(".claude/skills/gone").exists());
}

#[test]
fn mcp_servers_reach_the_other_global_config_with_every_other_key_untouched() {
    let (alpha, beta) = (Device::new("alpha"), Device::new("beta"));
    let alpha_own = json!({
        "oauthAccount": {"emailAddress": "alpha@example.com"},
        "projects": {"/work": {"hasTrustDialogAccepted": true}},
    });
    let beta_own = json!({
        "oauthAccount": {"emailAddress": "beta@example.com"},
        "numStartups": 3,
    });
    let mut alpha_config = alpha_own.clone();
    alpha_config["mcpServers"] = json!({"one": {"command": "one", "args": ["--x"]}});
    put(&alpha.at(GLOBAL_CONFIG), &alpha_config.to_string());
    put(&beta.at(GLOBAL_CONFIG), &beta_own.to_string());
    alpha.launch(0);
    beta.launch(0);
    paired(&alpha, &beta);

    let mut beta_expected = beta_own;
    beta_expected["mcpServers"] = alpha_config["mcpServers"].clone();
    wait_until("beta's config has alpha's mcpServers", || {
        global_config(&beta) == beta_expected
    });

    let mut beta_config = global_config(&beta);
    beta_config["mcpServers"] = json!({"two": {"type": "http", "url": "http://127.0.0.1:1"}});
    put(&beta.at(GLOBAL_CONFIG), &beta_config.to_string());
    let mut alpha_expected = alpha_own;
    alpha_expected["mcpServers"] = beta_config["mcpServers"].clone();
    wait_until("alpha's config has beta's mcpServers", || {
        global_config(&alpha) == alpha_expected
    });
    let keys: Vec<String> = (global_config(&alpha).as_object().unwrap().keys())
        .cloned()
        .collect();
    assert_eq!(keys, ["oauthAccount", "projects", "mcpServers"]);
    assert_eq!(global_config(&beta), beta_config);
}

#[test]
fn a_linked_skill_is_carried_and_a_change_from_another_device_is_written_through_the_link() {
    let (alpha, beta) = (Device::new("alpha"), Device::new("beta"));
    let kept = alpha.at("elsewhere/linked");
    put(&kept.join("SKILL.md"), "linked one");
    put(&alpha.at("dotfiles/settings.json"), "{\"theme\": \"dark\"}");
    fs::create_dir_all(alpha.at(".claude/skills")).unwrap();
    std::os::unix::fs::symlink(&kept, alpha.at(".claude/skills/linked")).unwrap();
    std::os::unix::fs::symlink(alpha.at("nowhere"), alpha.at(".claude/skills/dangling")).unwrap();
    std::os::unix::fs::symlink(
        alpha.at("dotfiles/settings.json"),
        alpha.at(".claude/settings.json"),
    )
    .unwrap();
    alpha.launch(0);
    beta.launch(0);
    paired(&alpha, &beta);

    let skill = ".claude/skills/linked/SKILL.md";
    wait_until("beta has the linked skill", || holds(&beta.at(skill), "linked one"));
    wait_until("beta has the linked settings", || {
        holds(&beta.at(".claude/settings.json"), "{\"theme\": \"dark\"}")
    });
    put(&beta.at(skill), "changed on beta");
    put(&beta.at(".claude/settings.json"), "{\"theme\": \"light\"}");
    wait_until("beta's change is written through alpha's link", || {
        holds(&kept.join("SKILL.md"), "changed on beta")
    });
    wait_until("beta's settings are written through alpha's link", || {
        holds(&alpha.at("dotfiles/settings.json"), "{\"theme\": \"light\"}")
    });
    for link in [".claude/skills/linked", ".claude/settings.json"] {
        let meta = fs::symlink_metadata(alpha.at(link)).unwrap();
        assert!(meta.file_type().is_symlink(), "{link} is no longer a link");
    }
    assert!(fs::symlink_metadata(beta.at(".claude/skills/dangling")).is_err());
    assert!(!alpha.recorded().iter().any(|name| name.contains("dangling")));
}

#[test]
fn nothing_off_the_list_is_carried() {
    let (alpha, beta) = (Device::new("alpha"), Device::new("beta"));
    let off = [
        ".claude/projects/-work/0b9e.jsonl",
        ".claude/history.jsonl",
        ".claude/skills/synced/0b9e_1c2d/x/SKILL.md",
        ".claude/plugins/installed_plugins.json",
        ".claude/backups/.claude.json.backup.1",
        ".claude/.credentials.json",
        ".config/opencode/opencode.db",
        ".claude/skills/y/.git/HEAD",
        ".claude/skills/y/.git/refs/heads/main",
        ".claude/agents/.git/config",
        ".claude/skills/.DS_Store",
        ".claude/skills/y/.DS_Store",
    ];
    for path in off {
        put(&alpha.at(path), "not carried");
    }
    put(&alpha.at(".claude/skills/y/SKILL.md"), "carried");
    put(&alpha.at(".config/opencode/opencode.json"), "{}");
    put(&alpha.at(".gemini/settings.json"), "{}");
    alpha.launch(0);
    beta.launch(0);
    paired(&alpha, &beta);

    wait_until("beta has what's on the list", || {
        holds(&beta.at(".claude/skills/y/SKILL.md"), "carried")
            && holds(&beta.at(".config/opencode/opencode.json"), "{}")
            && holds(&beta.at(".gemini/settings.json"), "{}")
    });
    let mut recorded = beta.recorded();
    recorded.sort();
    assert_eq!(
        recorded,
        [
            "claude/skills/y/SKILL.md",
            "gemini/settings.json",
            "opencode/opencode.json",
        ]
    );
    for path in off {
        assert!(!beta.at(path).exists(), "{path} was carried");
    }
}

/// Whether the file at `path` runs as a program.
fn executable(path: &Path) -> bool {
    fs::metadata(path).is_ok_and(|meta| meta.permissions().mode() & 0o111 != 0)
}

fn chmod(path: &Path, mode: u32) {
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
}

#[test]
fn a_skills_script_arrives_executable_and_a_change_of_mode_is_carried() {
    let (alpha, beta) = (Device::new("alpha"), Device::new("beta"));
    let (script, skill) = (".claude/skills/x/run.sh", ".claude/skills/x/SKILL.md");
    put(&alpha.at(script), "#!/bin/sh\necho x\n");
    chmod(&alpha.at(script), 0o755);
    put(&alpha.at(skill), "x");
    alpha.launch(0);
    beta.launch(0);
    paired(&alpha, &beta);

    wait_until("beta has the skill", || {
        holds(&beta.at(script), "#!/bin/sh\necho x\n") && holds(&beta.at(skill), "x")
    });
    wait_until("beta's script runs", || executable(&beta.at(script)));
    assert!(!executable(&beta.at(skill)), "the skill's text was made a program");

    chmod(&beta.at(script), 0o644);
    wait_until("alpha's script no longer runs", || !executable(&alpha.at(script)));
    chmod(&alpha.at(skill), 0o755);
    wait_until("beta's skill text runs", || executable(&beta.at(skill)));
}

#[test]
fn the_folders_are_where_the_login_shell_says() {
    let (mut alpha, beta) = (Device::new("alpha"), Device::new("beta"));
    alpha.host.profile = "CLAUDE_CONFIG_DIR=\"$HOME/elsewhere\"\nexport CLAUDE_CONFIG_DIR\n".to_owned();
    put(&alpha.at("elsewhere/skills/x/SKILL.md"), "from elsewhere");
    put(&alpha.at(".claude/skills/y/SKILL.md"), "not where the shell says");
    alpha.launch(0);
    beta.launch(0);
    paired(&alpha, &beta);

    wait_until("beta has the skill the login shell's folder holds", || {
        holds(&beta.at(".claude/skills/x/SKILL.md"), "from elsewhere")
    });
    put(&beta.at(".claude/skills/x/SKILL.md"), "changed on beta");
    wait_until("alpha's login folder has beta's change", || {
        holds(&alpha.at("elsewhere/skills/x/SKILL.md"), "changed on beta")
    });
    assert!(!beta.at(".claude/skills/y").exists(), "a folder the shell doesn't name was carried");
}

/// How many files there are under `folder`, all the way down.
fn files_under(folder: &Path) -> usize {
    let Ok(entries) = fs::read_dir(folder) else {
        return 0;
    };
    (entries.flatten())
        .map(|entry| match entry.file_type() {
            Ok(kind) if kind.is_dir() => files_under(&entry.path()),
            Ok(_) => 1,
            Err(_) => 0,
        })
        .sum()
}

#[test]
fn a_first_sync_of_thousands_of_files_takes_seconds() {
    const SKILLS: usize = 30;
    const FILES: usize = 100;
    let (alpha, beta) = (Device::new("alpha"), Device::new("beta"));
    for skill in 0..SKILLS {
        for file in 0..FILES {
            let path = format!(".claude/skills/s{skill}/f{file}.md");
            put(&alpha.at(&path), &format!("skill {skill}, file {file}"));
        }
    }
    let started = Instant::now();
    alpha.launch(0);
    beta.launch(0);
    paired(&alpha, &beta);

    let skills = beta.at(".claude/skills");
    wait_until("beta has every file", || files_under(&skills) == SKILLS * FILES);
    let took = started.elapsed();
    eprintln!("a first sync of {} files took {took:?}", SKILLS * FILES);
    assert_eq!(beta.records().len(), SKILLS * FILES);
    assert!(holds(&beta.at(".claude/skills/s29/f99.md"), "skill 29, file 99"));
}
