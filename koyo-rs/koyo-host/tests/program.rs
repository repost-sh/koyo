//! The headless host's program end to end (`docs/remote.md` 7.1): `koyo-host`, as this crate
//! builds it, hands each command to its daemon, run on a data folder of its own under the
//! checkout's `target/`. The program gets a home of its own there too, so nothing of the
//! person's is read or written.

#![expect(
    clippy::unwrap_used,
    reason = "a test fails loudly at the step that broke"
)]

#[path = "support/scratch.rs"]
mod scratch;

use std::path::PathBuf;
use std::process::{Command, Output};

const PROGRAM: &str = env!("CARGO_BIN_EXE_koyo-host");

/// A data folder and a home, removed when dropped.
struct Scratch {
    root: PathBuf,
}

impl Scratch {
    fn new(name: &str) -> Scratch {
        let root = scratch::scratch(name);
        std::fs::create_dir_all(root.join("d")).unwrap();
        std::fs::create_dir_all(root.join("h")).unwrap();
        Scratch { root }
    }

    /// `koyo-host` run as `words`, on this data folder and home.
    fn program(&self, words: &[&str]) -> Command {
        let home = self.root.join("h");
        let mut command = Command::new(PROGRAM);
        command
            .args(words)
            .env("KOYO_DATA_DIR", self.root.join("d"))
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
            "usage: koyo <termd | mcp | cli-chat | workspace | gateway | remote | install | update> \
             [ARG...]\n"
        } else {
            "usage: koyo <termd | mcp | cli-chat | workspace | gateway | remote> [ARG...]\n"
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
