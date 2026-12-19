//! The headless host's program end to end (`docs/remote.md` 7.1): `koyo-host`, as this crate
//! builds it, hands each command to its daemon, run on a data folder of its own under the
//! checkout's `target/`. The program gets a home of its own there too, and the system's `PATH`
//! alone, so nothing of the person's is read, written or run.

#![expect(
    clippy::unwrap_used,
    reason = "a test fails loudly at the step that broke"
)]

#[path = "support/login.rs"]
mod login;
#[path = "support/scratch.rs"]
mod scratch;

use std::path::PathBuf;
use std::process::{Command, Output};

const PROGRAM: &str = env!("CARGO_BIN_EXE_koyo-host");

/// A data folder and a home, whose login shell's `PATH` holds none of the machine's harnesses
/// ([`login::login_home`]), removed when dropped.
struct Scratch {
    root: PathBuf,
}

impl Scratch {
    fn new(name: &str) -> Scratch {
        let root = scratch::scratch(name);
        std::fs::create_dir_all(root.join("d")).unwrap();
        login::login_home(&root.join("h")).unwrap();
        Scratch { root }
    }

    /// `koyo-host` run as `words`, on this data folder and home.
    fn program(&self, words: &[&str]) -> Command {
        let home = self.root.join("h");
        let mut command = Command::new(PROGRAM);
        command
            .args(words)
            .env("KOYO_DATA_DIR", self.root.join("d"))
            .env("PATH", "/usr/bin:/bin")
            .env("HOME", &home)
            .env("XDG_CONFIG_HOME", home.join(".config"))
            .env("SHELL", "/bin/sh");
        command
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn said(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

#[test]
fn a_word_that_names_no_command_is_answered_with_the_commands() {
    let scratch = Scratch::new("unknown");
    for words in [&[][..], &["remotes"], &["app"]] {
        let output = scratch.program(words).output().unwrap();
        assert!(!output.status.success(), "{words:?}");
        let usage = if cfg!(target_os = "linux") {
            "usage: koyo <termd | holder | mcp | cli-chat | container | workspace | gateway | harnesses \
             | remote | install | update> [ARGS]\n"
        } else {
            "usage: koyo <termd | holder | mcp | cli-chat | container | workspace | gateway | harnesses \
             | remote> [ARGS]\n"
        };
        assert_eq!(said(&output), usage, "{words:?}");
    }
}

#[test]
fn each_command_reaches_its_daemon_which_answers_its_usage() {
    let scratch = Scratch::new("usage");
    for (word, usage, succeeds) in [
        (
            "termd",
            "koyo-termd: unknown argument --help; usage: koyo-termd",
            false,
        ),
        ("mcp", "usage: koyo mcp", true),
        ("cli-chat", "usage: koyo cli-chat run", false),
        ("container", "usage: koyo container exec", false),
        (
            "workspace",
            "koyo-workspaced: unknown argument --help; usage: koyo-workspaced",
            false,
        ),
        (
            "gateway",
            "koyo-gateway: unknown argument --help; usage: koyo-gateway",
            false,
        ),
        ("harnesses", "usage: koyo harnesses", false),
        ("remote", "usage: koyo remote on", false),
    ] {
        let output = scratch.program(&[word, "--help"]).output().unwrap();
        assert_eq!(
            output.status.success(),
            succeeds,
            "{word}: {}",
            said(&output)
        );
        assert!(
            said(&output).starts_with(usage),
            "{word}: {}",
            said(&output)
        );
    }
}

/// `koyo harnesses` prints where a harness is in the program's home and its version, as the
/// agent host reads them, or `null` for one that's nowhere, with where it looked; and on a host,
/// whose gateway keeps a main machine, Koyo's copy alone.
#[test]
fn a_harness_is_printed_with_its_version_or_as_nowhere_and_on_a_host_as_koyos_copy() {
    let scratch = Scratch::new("harnesses");
    let claude = scratch.root.join("h/.local/bin/claude");
    std::fs::create_dir_all(claude.parent().unwrap()).unwrap();
    let writes = r#"printf '#!/bin/sh\necho "2.1.0 (Claude Code)"\n' > "$1.$$" && chmod 755 "$1.$$" \
        && mv "$1.$$" "$1""#;
    let written = Command::new("/bin/sh")
        .args(["-c", writes, "sh"])
        .arg(&claude)
        .status()
        .unwrap();
    assert!(written.success());
    let data = scratch.root.join("d");
    let asked = |harness: &str| {
        let words = ["harnesses", harness, "--data", data.to_str().unwrap()];
        let output = scratch.program(&words).output().unwrap();
        assert!(output.status.success(), "{harness}: {}", said(&output));
        let printed: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        printed
    };
    let found = asked("claude");
    assert_eq!(
        found["found"],
        serde_json::json!({"executable": claude, "version": "2.1.0"})
    );
    let sought = |printed: &serde_json::Value| printed["sought"].as_array().unwrap().clone();
    assert!(sought(&found).contains(&serde_json::json!(claude)));
    let nowhere = asked("antigravity");
    assert_eq!(nowhere["found"], serde_json::Value::Null);
    assert!(!sought(&nowhere).is_empty(), "{nowhere}");

    let gateway = koyo_gateway_control::GatewayDir::in_data(&data);
    std::fs::create_dir_all(gateway.root()).unwrap();
    let main = koyo_gateway_control::DeviceId::from_bytes([7; 32]);
    let given = koyo_daemon::harnesses::Copies::in_data(&data).given();
    let host = koyo_gateway_control::as_host::AsHost { main, given };
    koyo_gateway_control::as_host::AsHost::save(&gateway, Some(&host)).unwrap();
    let copy = data.join("harnesses/.local/bin/claude");
    let on_a_host = asked("claude");
    assert_eq!(on_a_host["found"], serde_json::Value::Null, "the person's Claude Code was found");
    assert_eq!(sought(&on_a_host), [serde_json::json!(copy)]);
}

/// A Linux host's program installs only a version it was unpacked as, and updates only from an
/// `https://` address: each refuses, saying why, with its own exit.
#[cfg(target_os = "linux")]
#[test]
fn a_linux_program_installs_and_updates_only_as_its_words_allow() {
    const RELEASE: &str = env!("CARGO_PKG_VERSION");
    let scratch = Scratch::new("install");
    let output = scratch.program(&["install"]).output().unwrap();
    assert_eq!(output.status.code(), Some(1), "{}", said(&output));
    assert_eq!(
        said(&output),
        format!(
            "koyo install puts in place a version unpacked as versions/{RELEASE}.partial, and \
             this one runs from {PROGRAM}.\n"
        )
    );
    let sha256 = "0".repeat(64);
    let words = ["update", "0.2.0", "http://koyo.test", &sha256, "1"];
    let output = scratch.program(&words).output().unwrap();
    assert_eq!(output.status.code(), Some(2), "{}", said(&output));
    assert_eq!(
        said(&output),
        "Koyo fetches a release over HTTPS alone, and http://koyo.test isn't an https:// address.\n"
    );
}
