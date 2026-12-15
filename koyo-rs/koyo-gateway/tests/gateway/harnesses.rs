//! The harnesses' files across gateways, one way from a host's main machine (`docs/hosts.md`
//! 5.2), each gateway run on a home of its own under its folder, the host's copies' folders in its
//! data folder: a skill added on the main machine reaches the host's copy, changed there changes
//! there, removed is removed with the folder it leaves empty, and a change made on the host stays
//! there and never reaches the main machine, until the main machine's next change of it; a removal
//! made while the host was stopped holds when it returns; `mcpServers` reaches the copy's global
//! config with every other key of it untouched; a linked skill is carried as its files, and a
//! listed link moved to another as what it leads to now; a script arrives executable; the folders
//! are where the main machine's login shell says; thousands of files sync at once; nothing off the
//! list is carried; two main machines never write each other's files; the person's own folders on
//! the host are never written; and a host records no files.

use std::fs;
use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};
use std::time::Instant;

use koyo_gateway_control::kinds::FILE;
use koyo_gateway_control::{Record, Sha256, Value as Recorded};
use serde_json::{Value, json};

use super::{Host, follows, wait_until};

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

    /// Starts its gateway, which keeps the harnesses' files, on `port`, or one the system picks
    /// for 0.
    fn launch(&self, port: u16) {
        self.host.launch(port);
    }

    /// `path` in its home.
    fn at(&self, path: &str) -> PathBuf {
        self.home.join(path)
    }

    /// `path` in Koyo's folder of copies, as a copy's home.
    fn copy(&self, path: &str) -> PathBuf {
        self.host.data().join("harnesses").join(path)
    }

    fn records(&self) -> Vec<Record> {
        self.host.client().records(&FILE).unwrap()
    }

    /// The names of the files' records `of` wrote that its gateway holds, without `of`'s.
    fn recorded(&self, of: &Device) -> Vec<String> {
        let device = format!("{}/", of.host.device());
        (self.records().into_iter())
            .filter(|record| *record.value() != Recorded::Removed)
            .filter_map(|record| {
                let name = record.key().name.as_str().strip_prefix(&device)?.to_owned();
                Some(name)
            })
            .collect()
    }

    /// Whether `of`'s record of `name` it holds names `text`.
    fn records_as(&self, of: &Device, name: &str, text: &str) -> bool {
        let name = format!("{}/{name}", of.host.device());
        (self.records().into_iter()).any(|record| {
            record.key().name.as_str() == name
                && record.value().contents() == Some(Sha256::of(text.as_bytes()))
        })
    }
}

fn put(path: &Path, text: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

fn read(path: &Path) -> Option<String> {
    fs::read_to_string(path).ok()
}

fn holds(path: &Path, text: &str) -> bool {
    read(path).as_deref() == Some(text)
}

fn json_at(path: &Path) -> Value {
    serde_json::from_str(&read(path).unwrap_or_default()).unwrap_or_default()
}

/// Waits for the host to hold the main machine's record of `name` naming `text`.
fn settled(main: &Device, host: &Device, name: &str, text: &str) {
    wait_until("the host holds the main machine's record", || {
        host.records_as(main, name, text)
    });
}

#[test]
fn a_skill_added_and_changed_on_the_main_machine_reaches_the_hosts_copy_and_never_comes_back() {
    let (alpha, beta) = (Device::start("alpha"), Device::start("beta"));
    follows(&beta.host, &alpha.host);
    let skill = "skills/x/SKILL.md";
    let script = "skills/x/scripts/run.sh";
    put(&alpha.at(&format!(".claude/{skill}")), "one\n");
    put(&alpha.at(&format!(".claude/{script}")), "echo x\n");
    let copied = |path: &str| beta.copy(&format!(".claude/{path}"));
    wait_until("beta's copy has the skill", || {
        holds(&copied(skill), "one\n") && holds(&copied(script), "echo x\n")
    });
    assert!(!beta.at(".claude/skills").exists(), "the person's folder on beta was written");

    put(&alpha.at(&format!(".claude/{skill}")), "two\n");
    wait_until("beta's copy has alpha's change", || holds(&copied(skill), "two\n"));

    put(&copied(skill), "changed on beta\n");
    put(&alpha.at(".claude/CLAUDE.md"), "later\n");
    settled(&alpha, &beta, "claude/CLAUDE.md", "later\n");
    wait_until("beta's copy has alpha's next file", || {
        holds(&beta.copy(".claude/CLAUDE.md"), "later\n")
    });
    assert!(holds(&copied(skill), "changed on beta\n"), "beta's change was overwritten");
    assert!(holds(&alpha.at(&format!(".claude/{skill}")), "two\n"), "beta's change came back");
    assert!(beta.recorded(&beta).is_empty(), "beta recorded files");

    put(&alpha.at(&format!(".claude/{skill}")), "three\n");
    wait_until("alpha's next change replaces beta's", || holds(&copied(skill), "three\n"));
    fs::remove_dir_all(alpha.at(".claude/skills/x")).unwrap();
    wait_until("beta's skill is gone, its folder with it", || {
        !beta.copy(".claude/skills/x").exists()
    });
    assert!(beta.copy(".claude/skills").is_dir(), "the listed folder went too");
}

#[test]
fn a_removal_made_while_the_host_was_stopped_holds_when_it_returns() {
    let (alpha, beta) = (Device::start("alpha"), Device::start("beta"));
    follows(&beta.host, &alpha.host);
    let (gone, changed) = (".claude/skills/gone/SKILL.md", ".claude/settings.json");
    put(&alpha.at(gone), "first");
    put(&alpha.at(changed), "first");
    wait_until("beta has alpha's files", || {
        holds(&beta.copy(gone), "first") && holds(&beta.copy(changed), "first")
    });

    let port = beta.host.address().port();
    beta.host.stop();
    fs::remove_dir_all(alpha.at(".claude/skills/gone")).unwrap();
    put(&alpha.at(changed), "second");
    wait_until("alpha recorded its changes", || {
        alpha.records_as(&alpha, "claude/settings.json", "second")
            && !alpha.recorded(&alpha).contains(&"claude/skills/gone/SKILL.md".to_owned())
    });
    beta.launch(port);
    beta.host.linked(&alpha.host);

    wait_until("the removal made while away holds on beta", || {
        !beta.copy(".claude/skills/gone").exists()
    });
    wait_until("the change made while away is on beta", || holds(&beta.copy(changed), "second"));
}

#[test]
fn mcp_servers_reach_the_copys_global_config_with_every_other_key_untouched() {
    let (alpha, beta) = (Device::new("alpha"), Device::new("beta"));
    let mut alpha_config = json!({
        "oauthAccount": {"emailAddress": "alpha@example.com"},
        "projects": {"/work": {"hasTrustDialogAccepted": true}},
    });
    alpha_config["mcpServers"] = json!({"one": {"command": "one", "args": ["--x"]}});
    let copy_own = json!({"numStartups": 3});
    let persons = json!({"oauthAccount": {"emailAddress": "beta@example.com"}});
    put(&alpha.at(GLOBAL_CONFIG), &alpha_config.to_string());
    put(&beta.copy(GLOBAL_CONFIG), &copy_own.to_string());
    put(&beta.at(GLOBAL_CONFIG), &persons.to_string());
    alpha.launch(0);
    beta.launch(0);
    follows(&beta.host, &alpha.host);

    let mut expected = copy_own;
    expected["mcpServers"] = alpha_config["mcpServers"].clone();
    wait_until("the copy's config has alpha's mcpServers", || {
        json_at(&beta.copy(GLOBAL_CONFIG)) == expected
    });
    assert_eq!(json_at(&beta.at(GLOBAL_CONFIG)), persons, "the person's config on beta changed");

    let mut changed = json_at(&beta.copy(GLOBAL_CONFIG));
    changed["mcpServers"] = json!({"two": {"type": "http", "url": "http://127.0.0.1:1"}});
    put(&beta.copy(GLOBAL_CONFIG), &changed.to_string());
    put(&alpha.at(".claude/CLAUDE.md"), "later\n");
    settled(&alpha, &beta, "claude/CLAUDE.md", "later\n");
    wait_until("beta's copy has alpha's next file", || {
        holds(&beta.copy(".claude/CLAUDE.md"), "later\n")
    });
    assert_eq!(json_at(&alpha.at(GLOBAL_CONFIG)), alpha_config, "beta's change came back");
}

#[test]
fn a_linked_skill_is_carried_as_its_files() {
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
    follows(&beta.host, &alpha.host);

    let skill = ".claude/skills/linked/SKILL.md";
    wait_until("beta has the linked skill", || holds(&beta.copy(skill), "linked one"));
    wait_until("beta has the linked settings", || {
        holds(&beta.copy(".claude/settings.json"), "{\"theme\": \"dark\"}")
    });
    assert!(fs::symlink_metadata(beta.copy(".claude/skills/dangling")).is_err());
    assert!(!alpha.recorded(&alpha).iter().any(|name| name.contains("dangling")));
}

#[test]
fn a_listed_link_moved_to_another_target_is_recorded_as_what_it_leads_to_now() {
    let (alpha, beta) = (Device::new("alpha"), Device::new("beta"));
    let says = |side: &str| json!({"mcp": {"command": side}});
    for side in ["one", "two"] {
        let dotfiles = alpha.at(&format!("dotfiles/{side}"));
        put(&dotfiles.join("settings.json"), &says(side).to_string());
        put(&dotfiles.join("skills/x/SKILL.md"), &says(side).to_string());
        put(&dotfiles.join("claude.json"), &json!({"mcpServers": says(side)}).to_string());
    }
    let links = [
        ("settings.json", "settings.json", "claude/settings.json"),
        ("skills", "skills", "claude/skills/x/SKILL.md"),
        ("claude.json", ".claude.json", "claude/mcpServers"),
    ];
    let link = |side: &str, target: &str, at: &str| {
        let moving = alpha.at(&format!(".claude/{at}.moving"));
        let target = alpha.at(&format!("dotfiles/{side}/{target}"));
        std::os::unix::fs::symlink(target, &moving).unwrap();
        fs::rename(&moving, alpha.at(&format!(".claude/{at}"))).unwrap();
    };
    fs::create_dir_all(alpha.at(".claude")).unwrap();
    for (target, at, _) in links {
        link("one", target, at);
    }
    alpha.launch(0);
    beta.launch(0);
    follows(&beta.host, &alpha.host);
    for (_, _, name) in links {
        settled(&alpha, &beta, name, &says("one").to_string());
    }

    for (target, at, name) in links {
        link("two", target, at);
        settled(&alpha, &beta, name, &says("two").to_string());
    }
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
    follows(&beta.host, &alpha.host);

    wait_until("beta has what's on the list, of the harnesses a host has", || {
        holds(&beta.copy(".claude/skills/y/SKILL.md"), "carried")
            && holds(&beta.copy(".config/opencode/opencode.json"), "{}")
    });
    let mut recorded = beta.recorded(&alpha);
    recorded.sort();
    assert_eq!(
        recorded,
        [
            "claude/skills/y/SKILL.md",
            "gemini/settings.json",
            "opencode/opencode.json",
        ]
    );
    assert!(!beta.copy(".gemini").exists(), "Gemini CLI's settings reached a host");
    for path in off {
        assert!(!beta.copy(path).exists(), "{path} was carried");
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
    follows(&beta.host, &alpha.host);

    wait_until("beta has the skill", || {
        holds(&beta.copy(script), "#!/bin/sh\necho x\n") && holds(&beta.copy(skill), "x")
    });
    wait_until("beta's script runs", || executable(&beta.copy(script)));
    assert!(!executable(&beta.copy(skill)), "the skill's text was made a program");

    chmod(&alpha.at(skill), 0o755);
    wait_until("beta's skill text runs", || executable(&beta.copy(skill)));
}

#[test]
fn the_main_machines_folders_are_where_its_login_shell_says() {
    let (mut alpha, beta) = (Device::new("alpha"), Device::new("beta"));
    alpha.host.profile =
        "CLAUDE_CONFIG_DIR=\"$HOME/elsewhere\"\nexport CLAUDE_CONFIG_DIR\n".to_owned();
    put(&alpha.at("elsewhere/skills/x/SKILL.md"), "from elsewhere");
    put(&alpha.at(".claude/skills/y/SKILL.md"), "not where the shell says");
    alpha.launch(0);
    beta.launch(0);
    follows(&beta.host, &alpha.host);

    wait_until("beta has the skill the login shell's folder holds", || {
        holds(&beta.copy(".claude/skills/x/SKILL.md"), "from elsewhere")
    });
    assert!(!beta.copy(".claude/skills/y").exists(), "a folder the shell doesn't name was carried");
}

#[test]
fn two_main_machines_never_write_each_others_files() {
    let [alpha, beta, gamma, delta] = ["alpha", "beta", "gamma", "delta"].map(Device::start);
    beta.host.join(&alpha.host);
    alpha.host.linked(&beta.host);
    follows(&gamma.host, &alpha.host);
    follows(&delta.host, &beta.host);
    put(&alpha.at(".claude/CLAUDE.md"), "alpha's\n");
    put(&beta.at(".claude/CLAUDE.md"), "beta's\n");
    wait_until("each holds the other's record", || {
        alpha.records_as(&beta, "claude/CLAUDE.md", "beta's\n")
            && beta.records_as(&alpha, "claude/CLAUDE.md", "alpha's\n")
    });
    wait_until("each host has its own main machine's file", || {
        holds(&gamma.copy(".claude/CLAUDE.md"), "alpha's\n")
            && holds(&delta.copy(".claude/CLAUDE.md"), "beta's\n")
    });
    assert!(holds(&alpha.at(".claude/CLAUDE.md"), "alpha's\n"));
    assert!(holds(&beta.at(".claude/CLAUDE.md"), "beta's\n"));
    assert!(!beta.copy(".claude").exists() && !alpha.copy(".claude").exists());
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
    follows(&beta.host, &alpha.host);

    let skills = beta.copy(".claude/skills");
    wait_until("beta has every file", || files_under(&skills) == SKILLS * FILES);
    let took = started.elapsed();
    eprintln!("a first sync of {} files took {took:?}", SKILLS * FILES);
    assert_eq!(beta.recorded(&alpha).len(), SKILLS * FILES);
    assert!(holds(&beta.copy(".claude/skills/s29/f99.md"), "skill 29, file 99"));
}
