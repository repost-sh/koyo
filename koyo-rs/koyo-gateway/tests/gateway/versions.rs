//! The harnesses' versions across gateways (`docs/hosts.md` 5.2): a host keeps Koyo's copies of
//! its main machine's harnesses at its versions. Each gateway runs on a home of its own whose
//! login `PATH` is its `bin` (`login_home`), where stand-ins for the installers' programs are: a
//! `curl` that prints the stand-in for the installer it's asked for, Claude Code's putting a
//! `claude` of the version it's given in place as the real one does, through a link into its
//! versions, `OpenCode`'s an `opencode`; a `bash` that runs it, failing as often as the home's
//! `fails` says first; and a `tar`. Each says what it was asked, and the home it ran in, in the
//! device's home.
//!
//! A host that joined from its command line follows the main machine and one that joined as the
//! window joins doesn't, until it joins from its command line, and records nothing; a device
//! stops recording once the last host following it follows another or leaves; a host gets the
//! main machine's version installed with its home in Koyo's folder, brought up and down with it;
//! a harness the main machine drops loses its programs on the host and keeps its configuration
//! folder; the main machine installs nothing, even below the host; a Claude Code of the person's
//! on the host is never run or changed; Antigravity and Gemini CLI get no record on a host, a
//! copy whose installer needs a program the host lacks is recorded as needing it and one already
//! at its version as having it; an installer that fails is said and tried again; and every copy
//! to bring says it's installing while they install one after another.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use koyo_daemon::harnesses::record::{Bringing, Had, Installed};
use koyo_gateway_control::as_host::AsHost;
use koyo_gateway_control::kinds::{FOLLOWS, HARNESS};
use koyo_gateway_control::{DeviceId, Value};

use super::{Host, follows, wait_until};

/// Claude Code's installer as a stand-in, run in the home it's given: puts a `claude` printing
/// the version it's given among its versions, and links it in place, as the real one does.
const CLAUDE_INSTALLER: &str = r#"version="$1"
/bin/mkdir -p "$HOME/.local/bin" "$HOME/.local/share/claude/versions"
at="$HOME/.local/share/claude/versions/$version"
printf '#!/bin/sh\necho "%s (Claude Code)"\n' "$version" > "$at"
/bin/chmod 755 "$at"
/bin/ln -sfn "$at" "$HOME/.local/bin/claude"
"#;

/// `OpenCode`'s installer as a stand-in, given `--version <version>`: puts an `opencode` printing
/// it where the real one does.
const OPENCODE_INSTALLER: &str = r#"version="$2"
/bin/mkdir -p "$HOME/.opencode/bin"
printf '#!/bin/sh\necho "%s"\n' "$version" > "$HOME/.opencode/bin/opencode.$$"
/bin/chmod 755 "$HOME/.opencode/bin/opencode.$$"
/bin/mv "$HOME/.opencode/bin/opencode.$$" "$HOME/.opencode/bin/opencode"
"#;

/// A stand-in for `curl -fsSL <url>` of the device whose home is `{home}`: says what it was
/// asked, then prints the installer of that URL.
const CURL: &str = r#"echo "$*" >> '{home}/curl.log'
case "$2" in
  *claude.ai*) /bin/cat '{home}/claude-install.sh' ;;
  *opencode.ai*) /bin/cat '{home}/opencode-install.sh' ;;
esac"#;

/// A stand-in for `bash -s <arguments>`: says what it was asked and in which home, fails while
/// the device's `fails` counts down, then runs what it's given with the arguments.
const BASH: &str = r#"echo "$* HOME=$HOME" >> '{home}/bash.log'
if [ -s '{home}/fails' ]; then
  left=$(/bin/cat '{home}/fails')
  echo $((left - 1)) > '{home}/fails'
  if [ "$left" -gt 0 ]; then
    echo "Downloading..."
    echo "error: the download failed" >&2
    exit 1
  fi
fi
exec /bin/sh "$@""#;

/// A stand-in for `bash -s <arguments>` that holds every install until the device's `go` is
/// there, and says when it ended.
const HELD_BASH: &str = r#"echo "$* HOME=$HOME" >> '{home}/bash.log'
while [ ! -e '{home}/go' ]; do /bin/sleep 0.05; done
/bin/sh "$@"
ended=$?
echo ended >> '{home}/bash.log'
exit $ended"#;

/// A Claude Code of the person's on a host, which says it ran.
const PERSONS_CLAUDE: &str = r"echo ran >> '{home}/persons.log'
echo '2.0.0 (Claude Code)'";

/// A device: a gateway keeping the harnesses of a home of its own, with stand-ins for `curl`,
/// `bash` and `tar` on its login `PATH`.
struct Device {
    host: Host,
    home: PathBuf,
}

impl Device {
    fn new(name: &'static str) -> Device {
        let host = Host::new(name);
        let home = host.home();
        let device = Device { host, home };
        device.stand_in("bin/curl", CURL);
        device.stand_in("bin/bash", BASH);
        device.stand_in("bin/tar", "exit 0");
        fs::write(device.home.join("claude-install.sh"), CLAUDE_INSTALLER).unwrap();
        fs::write(device.home.join("opencode-install.sh"), OPENCODE_INSTALLER).unwrap();
        device
    }

    /// Puts the stand-in `script` at `path` in its home, `{home}` in it the home.
    fn stand_in(&self, path: &str, script: &str) {
        let script = script.replace("{home}", &self.home.display().to_string());
        program(&self.home.join(path), &script);
    }

    fn launch(&self) {
        self.host.launch(0);
    }

    /// Puts a `claude` of the person's of `version` where Claude Code's installer does.
    fn claude(&self, version: &str) {
        let path = self.home.join(".local/bin/claude");
        program(&path, &format!("echo '{version} (Claude Code)'"));
    }

    /// Puts an `opencode` of the person's of `version` where `OpenCode`'s installer does.
    fn opencode(&self, version: &str) {
        program(&self.home.join(".opencode/bin/opencode"), &format!("echo {version}"));
    }

    /// Koyo's folder of copies.
    fn copies(&self) -> PathBuf {
        self.host.data().join("harnesses")
    }

    /// What the program at `place` in Koyo's folder of copies says.
    fn copy_says(&self, place: &str) -> String {
        let said = Command::new(self.copies().join(place)).output().unwrap();
        String::from_utf8(said.stdout).unwrap()
    }

    /// What its gateway holds of `harness` as `of` has it.
    fn had(&self, of: &Device, harness: &str) -> Option<Had> {
        let name = format!("{}/{harness}", of.host.device());
        let records = self.host.client().records(HARNESS).unwrap();
        let held = records.into_iter().find(|held| held.key().name.as_str() == name)?;
        match held.value() {
            Value::Bytes(bytes) => Had::of(bytes.as_slice()),
            Value::Removed => None,
            other @ Value::Contents { .. } => panic!("{name} says {other:?}"),
        }
    }

    /// Whether its gateway records `harness` installed at `version` and nothing to bring it to.
    fn has(&self, harness: &str, version: &str) -> bool {
        self.had(self, harness) == Some(installed(version))
    }

    /// What `harness` it is bringing to what, as its record says.
    fn bringing(&self, harness: &str) -> Option<Bringing> {
        self.had(self, harness).and_then(|had| had.bringing)
    }

    /// Whom its gateway holds that `host` follows.
    fn holds_following(&self, host: &Device) -> Option<DeviceId> {
        let name = host.host.device().to_string();
        let records = self.host.client().records(FOLLOWS).unwrap();
        let held = records.into_iter().find(|held| held.key().name.as_str() == name)?;
        std::str::from_utf8(held.value().bytes()?).ok()?.parse().ok()
    }

    /// The main machine its gateway says it follows, in the file of what it is as a host.
    fn main_machine(&self) -> Option<DeviceId> {
        AsHost::read(&self.host.dir).unwrap().map(|host| host.main)
    }

    /// What its stand-in for `program` was asked, a line each.
    fn asked(&self, program: &str) -> Vec<String> {
        let log = fs::read_to_string(self.home.join(format!("{program}.log"))).unwrap_or_default();
        log.lines().map(str::to_owned).collect()
    }

    /// What its stand-in `bash` says it was asked to install `version` with, in Koyo's folder.
    fn installing(&self, args: &str) -> String {
        format!("-s {args} HOME={}", self.copies().display())
    }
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
fn a_host_joined_on_its_command_line_follows_and_one_joined_in_the_window_doesnt() {
    let (alpha, beta, gamma) = (Device::new("alpha"), Device::new("beta"), Device::new("gamma"));
    alpha.claude("2.1.0");
    gamma.claude("2.0.0");
    for device in [&alpha, &beta, &gamma] {
        device.launch();
    }
    follows(&beta.host, &alpha.host);
    gamma.host.join(&alpha.host);
    alpha.host.linked(&gamma.host);

    wait_until("beta has Claude Code 2.1.0", || beta.has("claude", "2.1.0"));
    wait_until("beta's gateway says it follows alpha", || {
        beta.main_machine() == Some(alpha.host.device())
    });
    wait_until("gamma holds alpha's record", || {
        gamma.had(&alpha, "claude") == Some(installed("2.1.0"))
    });
    assert_eq!(gamma.main_machine(), None);
    assert_eq!(gamma.had(&gamma, "claude"), None, "gamma recorded its Claude Code");
    assert!(gamma.asked("bash").is_empty(), "gamma ran an installer");

    gamma.host.follow(&alpha.host);
    wait_until("gamma, joined again from its command line, has Claude Code 2.1.0", || {
        gamma.has("claude", "2.1.0")
    });
    wait_until("gamma's gateway says it follows alpha", || {
        gamma.main_machine() == Some(alpha.host.device())
    });
}

#[test]
fn a_device_stops_recording_once_the_last_host_following_it_follows_another_or_leaves() {
    let [alpha, beta, gamma, delta] = ["alpha", "beta", "gamma", "delta"].map(Device::new);
    alpha.claude("2.1.0");
    gamma.claude("3.0.0");
    for device in [&alpha, &beta, &gamma, &delta] {
        device.launch();
    }
    follows(&beta.host, &alpha.host);
    follows(&delta.host, &gamma.host);
    wait_until("beta has alpha's Claude Code", || beta.has("claude", "2.1.0"));
    wait_until("delta has gamma's Claude Code", || delta.has("claude", "3.0.0"));

    follows(&beta.host, &gamma.host);
    wait_until("alpha holds that beta follows gamma", || {
        alpha.holds_following(&beta) == Some(gamma.host.device())
    });
    alpha.claude("2.1.4");
    gamma.claude("3.0.1");
    wait_until("beta and delta have gamma's Claude Code, changed after alpha's", || {
        beta.has("claude", "3.0.1") && delta.has("claude", "3.0.1")
    });
    assert!(alpha.has("claude", "2.1.0"), "alpha recorded, followed by no one");

    follows(&beta.host, &alpha.host);
    wait_until("beta, following alpha again, has its Claude Code", || {
        beta.has("claude", "2.1.4")
    });
    alpha.host.client().remove(beta.host.device()).unwrap();
    wait_until("alpha holds no host following it", || {
        alpha.holds_following(&beta).is_none()
    });
    alpha.claude("2.1.5");
    gamma.claude("3.0.2");
    wait_until("delta has gamma's Claude Code, changed after alpha's", || {
        delta.has("claude", "3.0.2")
    });
    assert!(alpha.has("claude", "2.1.4"), "alpha recorded once beta left");
}

#[test]
fn a_host_gets_its_main_machines_version_installed_with_its_home_in_koyos_folder() {
    let (alpha, beta) = (Device::new("alpha"), Device::new("beta"));
    alpha.claude("2.1.0");
    alpha.launch();
    beta.launch();
    follows(&beta.host, &alpha.host);

    wait_until("beta has Claude Code 2.1.0", || beta.has("claude", "2.1.0"));
    assert_eq!(beta.copy_says(".local/bin/claude"), "2.1.0 (Claude Code)\n");
    assert_eq!(beta.asked("curl"), ["-fsSL https://claude.ai/install.sh"]);
    assert_eq!(beta.asked("bash"), [beta.installing("2.1.0")]);
    assert!(!beta.home.join(".local/bin/claude").exists(), "it was installed in beta's home");
    wait_until("alpha holds beta's record", || {
        alpha.had(&beta, "claude") == Some(installed("2.1.0"))
    });
    assert!(alpha.asked("curl").is_empty(), "alpha ran an installer");
}

#[test]
fn the_main_machines_version_going_up_and_down_brings_the_hosts_copy_there() {
    let (alpha, beta) = (Device::new("alpha"), Device::new("beta"));
    alpha.claude("2.1.0");
    alpha.launch();
    beta.launch();
    follows(&beta.host, &alpha.host);
    wait_until("beta has Claude Code 2.1.0", || beta.has("claude", "2.1.0"));

    alpha.claude("2.1.4");
    wait_until("beta has Claude Code 2.1.4", || beta.has("claude", "2.1.4"));
    assert_eq!(beta.copy_says(".local/bin/claude"), "2.1.4 (Claude Code)\n");
    alpha.claude("2.0.9");
    wait_until("beta has Claude Code 2.0.9", || beta.has("claude", "2.0.9"));
    assert_eq!(beta.copy_says(".local/bin/claude"), "2.0.9 (Claude Code)\n");
    let asked = ["2.1.0", "2.1.4", "2.0.9"].map(|version| beta.installing(version));
    assert_eq!(beta.asked("bash"), asked);
    assert!(alpha.asked("bash").is_empty(), "alpha ran an installer");
}

#[test]
fn a_harness_the_main_machine_drops_loses_its_programs_on_the_host_and_keeps_its_configuration() {
    let (alpha, beta) = (Device::new("alpha"), Device::new("beta"));
    alpha.claude("2.1.0");
    alpha.opencode("1.4.0");
    alpha.launch();
    beta.launch();
    follows(&beta.host, &alpha.host);
    wait_until("beta has both copies", || {
        beta.has("claude", "2.1.0") && beta.has("opencode", "1.4.0")
    });
    let transcript = beta.copies().join(".claude/projects/-work/0b9e.jsonl");
    fs::create_dir_all(transcript.parent().unwrap()).unwrap();
    fs::write(&transcript, "{}\n").unwrap();

    fs::remove_file(alpha.home.join(".local/bin/claude")).unwrap();
    wait_until("beta's copy of Claude Code is gone", || {
        beta.had(&beta, "claude").is_none()
    });
    for program in [".local/bin/claude", ".local/share/claude"] {
        assert!(!beta.copies().join(program).exists(), "{program} stayed");
    }
    assert_eq!(fs::read_to_string(&transcript).unwrap(), "{}\n");
    assert_eq!(beta.copy_says(".opencode/bin/opencode"), "1.4.0\n");
    assert!(beta.has("opencode", "1.4.0"));
}

#[test]
fn the_main_machine_installs_nothing_even_when_the_host_has_a_newer_one() {
    let (alpha, beta) = (Device::new("alpha"), Device::new("beta"));
    alpha.claude("2.1.0");
    program(
        &beta.copies().join(".local/bin/claude"),
        "echo '2.2.0 (Claude Code)'",
    );
    alpha.launch();
    beta.launch();
    follows(&beta.host, &alpha.host);

    wait_until("beta's copy is brought down to 2.1.0", || beta.has("claude", "2.1.0"));
    assert_eq!(beta.asked("bash"), [beta.installing("2.1.0")]);
    wait_until("alpha holds beta's record", || {
        alpha.had(&beta, "claude") == Some(installed("2.1.0"))
    });
    assert!(alpha.has("claude", "2.1.0"));
    assert!(alpha.asked("curl").is_empty(), "alpha ran an installer");
    assert_eq!(
        fs::read_to_string(alpha.home.join(".local/bin/claude")).unwrap(),
        "#!/bin/sh\necho '2.1.0 (Claude Code)'\n"
    );
}

#[test]
fn a_claude_code_of_the_persons_on_a_host_is_never_run_or_changed() {
    let (alpha, beta) = (Device::new("alpha"), Device::new("beta"));
    alpha.claude("2.1.0");
    alpha.launch();
    beta.launch();
    follows(&beta.host, &alpha.host);
    wait_until("beta has Claude Code 2.1.0", || beta.has("claude", "2.1.0"));
    beta.stand_in("bin/claude", PERSONS_CLAUDE);
    beta.stand_in(".local/bin/claude", PERSONS_CLAUDE);
    let persons = || {
        ["bin/claude", ".local/bin/claude"].map(|place| fs::read(beta.home.join(place)).unwrap())
    };
    let theirs = persons();

    alpha.claude("2.1.4");
    wait_until("beta has Claude Code 2.1.4", || beta.has("claude", "2.1.4"));
    let port = beta.host.address().port();
    beta.host.stop();
    beta.host.launch(port);
    beta.host.linked(&alpha.host);
    alpha.claude("2.1.5");
    wait_until("beta, started again, has Claude Code 2.1.5", || beta.has("claude", "2.1.5"));

    assert!(beta.asked("persons").is_empty(), "the person's Claude Code ran");
    assert_eq!(persons(), theirs, "the person's Claude Code changed");
    let given = AsHost::read(&beta.host.dir).unwrap().unwrap().given;
    let copies = beta.copies().join(".local/bin");
    assert_eq!(given.path.first(), Some(&copies), "Koyo's copies aren't first on the PATH");
}

#[test]
fn antigravity_and_gemini_get_no_host_record_and_a_lacking_program_is_needed_unless_at_its_version()
{
    let (alpha, beta) = (Device::new("alpha"), Device::new("beta"));
    alpha.claude("2.1.0");
    alpha.opencode("1.4.0");
    program(&alpha.home.join("bin/gemini"), "echo 0.20.0");
    program(&alpha.home.join(".local/bin/agy"), "echo 'agy 1.2.0'");
    program(
        &beta.copies().join(".local/bin/claude"),
        "echo '2.1.0 (Claude Code)'",
    );
    fs::remove_file(beta.home.join("bin/curl")).unwrap();
    alpha.launch();
    beta.launch();
    follows(&beta.host, &alpha.host);

    let needs = Bringing::Needs {
        to: "1.4.0".to_owned(),
        program: "curl".to_owned(),
    };
    wait_until("beta says OpenCode needs curl", || {
        beta.bringing("opencode") == Some(needs.clone())
    });
    assert_eq!(beta.had(&beta, "opencode").unwrap().installed, None);
    assert!(beta.has("claude", "2.1.0"), "its copy at its version needs curl");
    for harness in ["antigravity", "gemini"] {
        assert_eq!(beta.had(&beta, harness), None, "beta recorded {harness}");
    }
    assert!(beta.asked("bash").is_empty(), "beta ran an installer");
    assert!(alpha.has("gemini", "0.20.0") && alpha.has("antigravity", "1.2.0"));
}

#[test]
fn an_installer_that_fails_is_said_and_tried_again() {
    let (alpha, beta) = (Device::new("alpha"), Device::new("beta"));
    alpha.claude("2.1.0");
    fs::write(beta.home.join("fails"), "1").unwrap();
    alpha.launch();
    beta.launch();
    follows(&beta.host, &alpha.host);

    let failed = Bringing::Failed {
        to: "2.1.0".to_owned(),
        error: "https://claude.ai/install.sh failed: it ended with exit status: 1: error: the \
                download failed"
            .to_owned(),
    };
    wait_until("beta says its install failed", || {
        beta.bringing("claude") == Some(failed.clone())
    });
    wait_until("beta has Claude Code 2.1.0", || beta.has("claude", "2.1.0"));
    assert_eq!(beta.asked("bash"), [beta.installing("2.1.0"), beta.installing("2.1.0")]);
}

#[test]
fn every_copy_to_bring_says_it_is_installing_while_they_install_one_after_another() {
    let (alpha, beta) = (Device::new("alpha"), Device::new("beta"));
    alpha.claude("2.1.0");
    alpha.opencode("1.4.0");
    beta.stand_in("bin/bash", HELD_BASH);
    alpha.launch();
    beta.launch();
    follows(&beta.host, &alpha.host);

    let installing = |to: &str| Some(Bringing::Installing { to: to.to_owned() });
    wait_until("beta says it installs both, Claude Code's installer running", || {
        beta.bringing("claude") == installing("2.1.0")
            && beta.bringing("opencode") == installing("1.4.0")
            && beta.asked("bash") == [beta.installing("2.1.0")]
    });
    fs::write(beta.home.join("go"), "").unwrap();
    wait_until("beta has both", || {
        beta.has("claude", "2.1.0") && beta.has("opencode", "1.4.0")
    });
    let (claude, opencode) = (beta.installing("2.1.0"), beta.installing("-- --version 1.4.0"));
    assert_eq!(
        beta.asked("bash"),
        [claude.as_str(), "ended", opencode.as_str(), "ended"],
        "one install at a time"
    );
}
