//! The harnesses' versions across gateways (`docs/hosts.md` 5.2), each gateway on a home of its own
//! whose login `PATH` is its `bin` (`login_home`), where stand-ins for the installers' programs
//! are: a `curl` that prints the home's `install.sh`, a stand-in for Claude Code's that puts a
//! `claude` of the version it's given in place, and a `bash` that runs it, failing as often as the
//! home's `fails` says first. A device with no Claude Code gets the pool's version installed; one
//! behind is brought up, and the one ahead isn't brought down; a harness updated in place is
//! recorded at once and brings the other device up; an installer that fails is said and tried
//! again; a harness whose installer takes no version, or needs a program the device lacks, is
//! recorded with why while the others go on; and every harness behind says it's installing while
//! they install one after another.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use koyo_daemon::harnesses::record::{Bringing, Had, Installed};
use koyo_gateway_control::Value;
use koyo_gateway_control::kinds::HARNESS;

use super::{Host, wait_until};

/// What the stand-in `curl` prints: Claude Code's installer as a stand-in, which puts a `claude`
/// printing the version it's given in place, as the real one does through `claude install`.
const CLAUDE_INSTALLER: &str = r#"version="$1"
/bin/mkdir -p "$HOME/.local/bin"
printf '#!/bin/sh\necho "%s (Claude Code)"\n' "$version" > "$HOME/.local/bin/claude.$$"
/bin/chmod 755 "$HOME/.local/bin/claude.$$"
/bin/mv "$HOME/.local/bin/claude.$$" "$HOME/.local/bin/claude"
"#;

/// A stand-in for `curl -fsSL <url>`: says what it was asked, then prints the installer.
const CURL: &str = r#"echo "$*" >> "$HOME/curl.log"
/bin/cat "$HOME/install.sh""#;

/// A stand-in for `bash -s <arguments>`: says what it was asked, fails while the home's `fails`
/// counts down, then runs what it's given with the arguments.
const BASH: &str = r#"echo "$*" >> "$HOME/bash.log"
if [ -s "$HOME/fails" ]; then
  left=$(/bin/cat "$HOME/fails")
  echo $((left - 1)) > "$HOME/fails"
  if [ "$left" -gt 0 ]; then
    echo "Downloading..."
    echo "error: the download failed" >&2
    exit 1
  fi
fi
exec /bin/sh "$@""#;

/// A stand-in for `bash -s <arguments>` that holds every install until the home's `go` is there.
const HELD_BASH: &str = r#"echo "$*" >> "$HOME/bash.log"
while [ ! -e "$HOME/go" ]; do /bin/sleep 0.05; done
exec /bin/sh "$@""#;

/// A stand-in for `npm install -g <package>@<version>`: says what it was asked, then puts a
/// `gemini` printing that version on the login `PATH`, as Gemini CLI's package does.
const NPM: &str = r#"echo "$*" >> "$HOME/npm.log"
version="${3##*@}"
printf '#!/bin/sh\necho "%s"\n' "$version" > "$HOME/bin/gemini.$$"
/bin/chmod 755 "$HOME/bin/gemini.$$"
/bin/mv "$HOME/bin/gemini.$$" "$HOME/bin/gemini""#;

/// A device: a gateway keeping the harnesses of a home of its own, with stand-ins for `curl` and
/// `bash` on its login `PATH`.
struct Device {
    host: Host,
    home: PathBuf,
}

impl Device {
    fn new(name: &'static str) -> Device {
        let host = Host::new(name);
        let home = host.home();
        program(&home.join("bin/curl"), CURL);
        program(&home.join("bin/bash"), BASH);
        fs::write(home.join("install.sh"), CLAUDE_INSTALLER).unwrap();
        Device { host, home }
    }

    fn launch(&self) {
        self.host.launch(0);
    }

    /// Puts a `claude` of `version` where Claude Code's installer does.
    fn claude(&self, version: &str) {
        let path = self.home.join(".local/bin/claude");
        program(&path, &format!("echo '{version} (Claude Code)'"));
    }

    /// What its gateway holds of `harness` as `of` has it.
    fn had(&self, of: &Device, harness: &str) -> Option<Had> {
        let name = format!("{}/{harness}", of.host.device());
        let records = self.host.client().records(HARNESS).unwrap();
        let held = records.into_iter().find(|held| held.key().name.as_str() == name)?;
        match held.value() {
            Value::Bytes(bytes) => Had::of(bytes.as_slice()),
            other => panic!("{name} says {other:?}"),
        }
    }

    /// Whether its gateway records `harness` installed at `version` and nothing to bring it to.
    fn has(&self, harness: &str, version: &str) -> bool {
        self.had(self, harness) == Some(installed(version))
    }

    /// What its stand-in for `program` was asked, a line each.
    fn asked(&self, program: &str) -> Vec<String> {
        let log = fs::read_to_string(self.home.join(format!("{program}.log"))).unwrap_or_default();
        log.lines().map(str::to_owned).collect()
    }

    /// What its `claude` says its version is.
    fn claude_says(&self) -> String {
        let said = Command::new(self.home.join(".local/bin/claude")).output().unwrap();
        String::from_utf8(said.stdout).unwrap()
    }
}

/// `one` and `other` in one pool, linked.
fn paired(one: &Device, other: &Device) {
    other.host.join(&one.host);
    one.host.linked(&other.host);
}

fn installed(version: &str) -> Had {
    Had {
        installed: Some(Installed {
            version: Some(version.to_owned()),
        }),
        bringing: None,
    }
}

/// A program at `path` that runs `script`. A process of its own writes it beside its place and
/// moves it there whole, so no test runs one still open for writing.
fn program(path: &Path, script: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let writes =
        r#"printf '#!/bin/sh\n%s\n' "$1" > "$2.$$" && chmod 755 "$2.$$" && mv "$2.$$" "$2""#;
    let written = Command::new("/bin/sh")
        .args(["-c", writes, "sh", script])
        .arg(path)
        .status()
        .unwrap();
    assert!(written.success(), "{} wasn't written", path.display());
}

#[test]
fn a_device_without_claude_code_gets_the_pools_version_installed() {
    let (alpha, beta) = (Device::new("alpha"), Device::new("beta"));
    alpha.claude("2.1.0");
    alpha.launch();
    beta.launch();
    wait_until("alpha records its Claude Code", || alpha.has("claude", "2.1.0"));
    assert_eq!(beta.had(&beta, "claude"), None, "beta recorded a Claude Code it hasn't");
    paired(&alpha, &beta);

    wait_until("beta has Claude Code 2.1.0", || beta.has("claude", "2.1.0"));
    assert_eq!(beta.claude_says(), "2.1.0 (Claude Code)\n");
    assert_eq!(beta.asked("curl"), ["-fsSL https://claude.ai/install.sh"]);
    assert_eq!(beta.asked("bash"), ["-s 2.1.0"]);
    wait_until("alpha holds beta's record", || {
        alpha.had(&beta, "claude") == Some(installed("2.1.0"))
    });
    assert_eq!(alpha.asked("curl"), Vec::<String>::new(), "alpha ran an installer");
}

#[test]
fn a_device_behind_the_pool_is_brought_up_and_the_one_ahead_is_never_brought_down() {
    let (alpha, beta) = (Device::new("alpha"), Device::new("beta"));
    alpha.claude("2.1.3");
    beta.claude("2.1.0");
    alpha.launch();
    beta.launch();
    wait_until("beta records its Claude Code", || beta.has("claude", "2.1.0"));
    paired(&alpha, &beta);

    wait_until("beta has Claude Code 2.1.3", || beta.has("claude", "2.1.3"));
    assert_eq!(beta.claude_says(), "2.1.3 (Claude Code)\n");
    assert_eq!(beta.asked("bash"), ["-s 2.1.3"]);
    wait_until("alpha holds beta's record", || {
        alpha.had(&beta, "claude") == Some(installed("2.1.3"))
    });
    assert!(alpha.has("claude", "2.1.3"));
    assert_eq!(alpha.asked("bash"), Vec::<String>::new(), "alpha ran an installer");
}

#[test]
fn a_harness_updated_in_place_is_recorded_at_once_and_brings_the_other_device_up() {
    let (alpha, beta) = (Device::new("alpha"), Device::new("beta"));
    alpha.claude("2.1.0");
    beta.claude("2.1.0");
    alpha.launch();
    beta.launch();
    paired(&alpha, &beta);
    wait_until("each holds the other's record", || {
        alpha.had(&beta, "claude") == Some(installed("2.1.0"))
            && beta.had(&alpha, "claude") == Some(installed("2.1.0"))
    });

    alpha.claude("2.1.4");
    wait_until("alpha records its update", || alpha.has("claude", "2.1.4"));
    wait_until("beta has Claude Code 2.1.4", || beta.has("claude", "2.1.4"));
    assert_eq!(beta.asked("bash"), ["-s 2.1.4"]);
    assert_eq!(alpha.asked("bash"), Vec::<String>::new(), "alpha ran an installer");
}

#[test]
fn an_installer_that_fails_is_said_and_tried_again() {
    let (alpha, beta) = (Device::new("alpha"), Device::new("beta"));
    alpha.claude("2.1.0");
    fs::write(beta.home.join("fails"), "1").unwrap();
    alpha.launch();
    beta.launch();
    paired(&alpha, &beta);

    let failed = Bringing::Failed {
        to: "2.1.0".to_owned(),
        error: "https://claude.ai/install.sh failed: it ended with exit status: 1: error: the \
                download failed"
            .to_owned(),
    };
    wait_until("beta says its install failed", || {
        beta.had(&beta, "claude").and_then(|had| had.bringing) == Some(failed.clone())
    });
    wait_until("beta has Claude Code 2.1.0", || beta.has("claude", "2.1.0"));
    assert_eq!(beta.asked("bash"), ["-s 2.1.0", "-s 2.1.0"]);
}

#[test]
fn a_harness_that_cant_be_installed_is_said_with_why_and_the_others_go_on() {
    let (alpha, beta) = (Device::new("alpha"), Device::new("beta"));
    alpha.claude("2.1.0");
    program(&alpha.home.join("bin/gemini"), "echo 0.20.0");
    program(&alpha.home.join(".local/bin/agy"), "echo 'agy 1.2.0'");
    alpha.launch();
    beta.launch();
    paired(&alpha, &beta);

    wait_until("beta has Claude Code 2.1.0", || beta.has("claude", "2.1.0"));
    let needs_npm = Bringing::Needs {
        to: "0.20.0".to_owned(),
        program: "npm".to_owned(),
    };
    let no_version = Bringing::NoVersion {
        to: "1.2.0".to_owned(),
    };
    wait_until("beta says why it hasn't Gemini or Antigravity", || {
        let bringing = |harness| beta.had(&beta, harness).and_then(|had| had.bringing);
        bringing("gemini") == Some(needs_npm.clone())
            && bringing("antigravity") == Some(no_version.clone())
    });
    assert_eq!(beta.had(&beta, "gemini").unwrap().installed, None);
    assert_eq!(beta.asked("curl"), ["-fsSL https://claude.ai/install.sh"]);
    assert!(alpha.has("gemini", "0.20.0") && alpha.has("antigravity", "1.2.0"));
}

#[test]
fn every_harness_behind_says_it_is_installing_while_they_install_one_after_another() {
    let (alpha, beta) = (Device::new("alpha"), Device::new("beta"));
    alpha.claude("2.1.0");
    program(&alpha.home.join("bin/gemini"), "echo 0.20.0");
    program(&beta.home.join("bin/bash"), HELD_BASH);
    program(&beta.home.join("bin/npm"), NPM);
    alpha.launch();
    beta.launch();
    paired(&alpha, &beta);

    let installing = |to: &str| Some(Bringing::Installing { to: to.to_owned() });
    wait_until("beta says it installs both, Gemini CLI waiting its turn", || {
        let bringing = |harness| beta.had(&beta, harness).and_then(|had| had.bringing);
        bringing("claude") == installing("2.1.0") && bringing("gemini") == installing("0.20.0")
    });
    assert!(beta.asked("npm").is_empty(), "one install at a time");
    fs::write(beta.home.join("go"), "").unwrap();
    wait_until("beta has both", || {
        beta.has("claude", "2.1.0") && beta.has("gemini", "0.20.0")
    });
    assert_eq!(beta.asked("npm"), ["install -g @google/gemini-cli@0.20.0"]);
}
