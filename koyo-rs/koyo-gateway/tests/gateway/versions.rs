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
//! window joins doesn't, until it joins from its command line, and records nothing; a host whose
//! window then shows a code is a main machine again, following no one; a host gets the main
//! machine's
//! version installed with its home in Koyo's folder, brought up and down with it; a harness the
//! main machine drops loses its programs on the host and keeps its configuration folder; the main
//! machine installs nothing, even below the host; a Claude Code of the person's on the host is
//! never run or changed; Antigravity and Gemini CLI are recorded as never put on a host, and a
//! copy whose installer needs a program the host lacks as needing it, while the others go on; an
//! installer that fails is said and tried again; and every copy to bring says it's installing
//! while they install one after another.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use koyo_daemon::harnesses::record::{Bringing, Had, Installed};
use koyo_gateway_control::Value;
use koyo_gateway_control::harness_role::{self, HarnessRole};
use koyo_gateway_control::kinds::HARNESS;
use koyo_gateway_control::start::StartEnvironment;

use super::{Host, wait_until};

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

/// `host` in `main`'s pool, linked, following it as its main machine.
fn follows(host: &Device, main: &Device) {
    host.host.follow(&main.host);
    main.host.linked(&host.host);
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
    follows(&beta, &alpha);
    gamma.host.join(&alpha.host);
    alpha.host.linked(&gamma.host);
    let follows_alpha = HarnessRole::Follows {
        main: alpha.host.device(),
    };

    wait_until("beta has Claude Code 2.1.0", || beta.has("claude", "2.1.0"));
    assert_eq!(harness_role::read(&beta.host.dir).unwrap(), follows_alpha);
    wait_until("gamma holds alpha's record", || {
        gamma.had(&alpha, "claude") == Some(installed("2.1.0"))
    });
    assert_eq!(harness_role::read(&gamma.host.dir).unwrap(), HarnessRole::Neither);
    assert_eq!(gamma.had(&gamma, "claude"), None, "gamma recorded its Claude Code");
    assert!(gamma.asked("bash").is_empty(), "gamma ran an installer");

    gamma.host.follow(&alpha.host);
    assert_eq!(harness_role::read(&gamma.host.dir).unwrap(), follows_alpha);
    wait_until("gamma, joined again from its command line, has Claude Code 2.1.0", || {
        gamma.has("claude", "2.1.0")
    });
    beta.host.follow(&alpha.host);
    assert_eq!(harness_role::read(&beta.host.dir).unwrap(), follows_alpha);

    beta.claude("2.0.0");
    beta.host.code();
    assert_eq!(harness_role::read(&beta.host.dir).unwrap(), HarnessRole::Records);
    wait_until("alpha holds beta's own Claude Code, not its copy", || {
        alpha.had(&beta, "claude") == Some(installed("2.0.0"))
    });
}

#[test]
fn a_host_gets_its_main_machines_version_installed_with_its_home_in_koyos_folder() {
    let (alpha, beta) = (Device::new("alpha"), Device::new("beta"));
    alpha.claude("2.1.0");
    alpha.launch();
    beta.launch();
    alpha.host.code();
    wait_until("alpha, its window showing a code, records its Claude Code", || {
        alpha.has("claude", "2.1.0")
    });
    follows(&beta, &alpha);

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
    follows(&beta, &alpha);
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
    follows(&beta, &alpha);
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
    follows(&beta, &alpha);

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
    follows(&beta, &alpha);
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
    let given = StartEnvironment::read(&beta.host.dir).unwrap();
    let path = given.vars().find(|(name, _)| *name == "PATH").unwrap().1.to_owned();
    let copies = beta.copies().join(".local/bin").display().to_string();
    assert!(path.starts_with(&copies), "Koyo's copies aren't first on the PATH: {path}");
}

#[test]
fn antigravity_and_gemini_are_recorded_as_never_put_on_a_host_and_a_lacking_program_as_needed() {
    let (alpha, beta) = (Device::new("alpha"), Device::new("beta"));
    alpha.claude("2.1.0");
    alpha.opencode("1.4.0");
    program(&alpha.home.join("bin/gemini"), "echo 0.20.0");
    program(&alpha.home.join(".local/bin/agy"), "echo 'agy 1.2.0'");
    fs::remove_file(beta.home.join("bin/tar")).unwrap();
    alpha.launch();
    beta.launch();
    follows(&beta, &alpha);

    wait_until("beta has Claude Code 2.1.0", || beta.has("claude", "2.1.0"));
    let why = [
        ("antigravity", Bringing::NoVersion { to: "1.2.0".to_owned() }),
        ("gemini", Bringing::UpdatesItself { to: "0.20.0".to_owned() }),
        ("opencode", Bringing::Needs { to: "1.4.0".to_owned(), program: "tar".to_owned() }),
    ];
    wait_until("beta says why it hasn't Antigravity, Gemini or OpenCode", || {
        why.iter().all(|(harness, why)| beta.bringing(harness).as_ref() == Some(why))
    });
    for (harness, _) in &why {
        assert_eq!(beta.had(&beta, harness).unwrap().installed, None, "{harness}");
    }
    assert_eq!(beta.asked("curl"), ["-fsSL https://claude.ai/install.sh"]);
    assert!(alpha.has("gemini", "0.20.0") && alpha.has("antigravity", "1.2.0"));
}

#[test]
fn an_installer_that_fails_is_said_and_tried_again() {
    let (alpha, beta) = (Device::new("alpha"), Device::new("beta"));
    alpha.claude("2.1.0");
    fs::write(beta.home.join("fails"), "1").unwrap();
    alpha.launch();
    beta.launch();
    follows(&beta, &alpha);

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
    follows(&beta, &alpha);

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
