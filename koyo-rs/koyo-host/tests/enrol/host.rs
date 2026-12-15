//! A server for the script's run: its folder, with the home of the user SSH signs in as and the
//! user `koyo`'s, its stand-ins and their state, the release they serve; and how a run went.

use std::ffi::OsStr;
use std::path::PathBuf;
use std::process::Command;

use koyo_host::enrol::{self, Artifact, Facts, Linux, Mac};

use super::stand_ins::{self, State};
use super::{ARTIFACTS, FEED, REQUIREMENT, SANDBOX, release, scratch};

/// A server: its folder, the shell its `sh` is, and the release's artifact its stand-ins serve.
pub struct Host {
    pub root: PathBuf,
    shell: &'static str,
    artifact: Artifact,
}

/// How a run ended: its exit code, what it said on each output, and what it called.
#[derive(Debug)]
pub struct Ran {
    pub code: Option<i32>,
    pub out: String,
    pub err: String,
    pub calls: Vec<String>,
}

impl Host {
    pub fn new(name: &str, shell: &'static str, state: State) -> Host {
        let root = scratch::scratch(name);
        for folder in ["h", "release"] {
            std::fs::create_dir_all(root.join(folder)).unwrap();
        }
        stand_ins::programs(&root.join("made"), ("0.3.0", super::BUILD), &root.join("calls"));
        let (sha256, bytes) = release::artifact(
            &root.join("made"),
            &root.join("release/koyo-0.3.0-x86_64-unknown-linux-gnu.tar.gz"),
        );
        stand_ins::write(&root, state, shell);
        stand_ins::system(&root.join("system"));
        Host {
            root,
            shell,
            artifact: Artifact {
                sha256,
                bytes,
                glibc: "2.36".to_owned(),
            },
        }
    }

    /// The home of the user SSH signs in as.
    pub fn home(&self) -> PathBuf {
        self.root.join("h")
    }

    /// Has Koyo run as the user SSH signs in as, from an earlier Add Host: its gateway's job
    /// registered with that user's service manager.
    pub fn with_earlier_koyo(self) -> Host {
        let units = self.home().join(".config/systemd/user");
        std::fs::create_dir_all(&units).unwrap();
        std::fs::write(units.join("codes.koyo.desktop.gateway.service"), "").unwrap();
        self
    }

    /// The user `koyo`'s home.
    pub fn koyo_home(&self) -> PathBuf {
        self.root.join("k")
    }

    /// What the server keeps as `name` of its state, if it has it: `drop-in`, the drop-in for
    /// the user `koyo`'s service manager; `groups`, `koyo`'s; `linger`, `manager` and `lxcfs`,
    /// there when `koyo` lingers, its manager runs and lxcfs does; `incus.socket` and
    /// `unix.socket`, there when Incus's socket unit runs and the socket file it listens at is
    /// there; and its firewall's, as
    /// `stand_ins::firewalls` and `stand_ins::services` keep them: `nftables-unit` and
    /// `nftables-program`, Koyo's unit for nftables and the program it runs, `koyo-nftables`,
    /// there when that unit is enabled and has run, and `nft.<family>.<table>.<chain>`, the rules
    /// put first in a chain; `ufw-rules`; `firewalld-zone` and `firewalld-policy`, Koyo's zone and
    /// policy for firewalld, and `zone-loaded` and `policy-loaded`, what firewalld runs of them.
    pub fn kept(&self, name: &str) -> Option<String> {
        std::fs::read_to_string(self.root.join("kept").join(name)).ok()
    }

    /// Drops Koyo's rules from the server's nftables ruleset, as `nftables.service`'s restart
    /// does: it flushes the ruleset, then loads `/etc/nftables.conf` again, which has none.
    pub fn flush_nftables(&self) {
        for entry in std::fs::read_dir(self.root.join("kept")).unwrap() {
            let path = entry.unwrap().path();
            if (path.file_name().and_then(OsStr::to_str))
                .is_some_and(|name| name.starts_with("nft."))
            {
                std::fs::remove_file(path).unwrap();
            }
        }
    }

    /// Runs the program Koyo's unit for nftables runs, as the unit runs it each time
    /// `nftables.service` starts, restarts or reloads.
    pub fn run_nftables_unit(&self) -> Ran {
        self.sh(&[self.root.join("kept/nftables-program").as_os_str()])
    }

    /// The facts of an enrolment of the server as the person named it, `buildbox`, which isn't
    /// its own name ([`stand_ins::NODE`]).
    pub fn facts(&self) -> Facts {
        Facts {
            host: "buildbox".to_owned(),
            version: "0.3.0".to_owned(),
            commit: super::COMMIT.to_owned(),
            linux: Some(Linux {
                artifacts: ARTIFACTS.to_owned(),
                aarch64: self.artifact.clone(),
                x86_64: self.artifact.clone(),
            }),
            mac: Some(Mac {
                feed: FEED.to_owned(),
                requirement: REQUIREMENT.to_owned(),
            }),
            join: "100.101.102.103 · 4821 9937".parse().unwrap(),
        }
    }

    /// Runs the script with `facts` as `ssh` has the server's login shell run its command.
    pub fn run(&self, facts: &Facts) -> Ran {
        let command = enrol::command(&enrol::script(facts).unwrap());
        self.sh(&[OsStr::new("-c"), OsStr::new(&command)])
    }

    /// Runs the shell under test with `arguments`, its stand-ins first on the `PATH`, then the
    /// system's own programs it has; on a Mac, in a sandbox that keeps it out of `/Applications`.
    fn sh(&self, arguments: &[&OsStr]) -> Ran {
        let mut run = if cfg!(target_os = "macos") {
            let mut sandboxed = Command::new("/usr/bin/sandbox-exec");
            sandboxed.args(["-p", SANDBOX, self.shell]);
            sandboxed
        } else {
            Command::new(self.shell)
        };
        let path = format!(
            "{}:{}",
            self.root.join("bin").display(),
            self.root.join("system").display()
        );
        let ran = run
            .args(arguments)
            .env_clear()
            .env("HOME", self.home())
            .env("PATH", path)
            .output()
            .unwrap();
        let calls = std::fs::read_to_string(self.root.join("calls")).unwrap_or_default();
        let _ = std::fs::remove_file(self.root.join("calls"));
        Ran {
            code: ran.status.code(),
            out: String::from_utf8(ran.stdout).unwrap(),
            err: String::from_utf8(ran.stderr).unwrap(),
            calls: calls.lines().map(str::to_owned).collect(),
        }
    }

    /// The names in `folder` under the user `koyo`'s home.
    pub fn names(&self, folder: &str) -> Vec<String> {
        let mut names: Vec<String> = match std::fs::read_dir(self.koyo_home().join(folder)) {
            Ok(entries) => (entries.map(|entry| entry.unwrap().file_name()))
                .map(|name| name.to_string_lossy().into_owned())
                .collect(),
            Err(_) => Vec::new(),
        };
        names.sort();
        names
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

impl Ran {
    /// The calls of the programs named.
    pub fn of(&self, programs: &[&str]) -> Vec<&str> {
        (self.calls.iter())
            .map(String::as_str)
            .filter(|call| {
                programs
                    .iter()
                    .any(|program| call.split(' ').next() == Some(program))
            })
            .collect()
    }

    /// The calls of `program`, and those of `sudo` that ran it.
    pub fn as_root(&self, program: &str) -> Vec<&str> {
        (self.calls.iter())
            .map(String::as_str)
            .filter(|call| runs(call) == Some(program))
            .collect()
    }

    /// The calls that change the server, as root or as the user `koyo`: those of the programs
    /// that make and change users, install packages and files, fetch Koyo and change a
    /// firewall; `systemctl`'s, `loginctl`'s and the firewalls' but their questions, asked as they
    /// are or through `sudo`; and every switch of user, `sudo`'s and `runuser`'s, but the one that
    /// asks Incus whether it answers `koyo`.
    pub fn changes(&self) -> Vec<&str> {
        let asks_incus = " incus info local:";
        let questions = [
            "systemctl --user show-environment",
            "systemctl is-active ",
            "systemctl is-enabled ",
            "systemctl show ",
            "loginctl show-user ",
            "env LC_ALL=C ufw status",
            "ufw status",
            "ufw show added",
            "firewall-cmd --zone=koyo --query-interface=",
            "firewall-cmd --policy=koyo-out --query-ingress-zone=",
            "nft list ",
        ];
        let changing = [
            "useradd",
            "usermod",
            "install",
            "systemctl",
            "loginctl",
            "sudo",
            "runuser",
            "curl",
            "koyo",
            "apt-get",
            "dnf",
            "zypper",
            "pacman",
            "nft",
            "ufw",
            "firewall-cmd",
        ];
        (self.of(&changing).into_iter())
            .filter(|call| {
                let asked = call.strip_prefix("sudo ").unwrap_or(call);
                !questions.iter().any(|question| asked.starts_with(question))
                    && !call.ends_with(asks_incus)
            })
            .collect()
    }

    /// The changes made by `programs`, as they are or through `sudo`.
    pub fn changes_by(&self, programs: &[&str]) -> Vec<&str> {
        (self.changes().into_iter())
            .filter(|call| programs.iter().any(|&name| runs(call) == Some(name)))
            .collect()
    }
}

/// The program `call` runs: its own, or the one `sudo` runs, as it is or through `env` and the
/// variables `env` sets.
fn runs(call: &str) -> Option<&str> {
    let mut words = call.split(' ');
    let mut program = words.next()?;
    if program == "sudo" {
        program = words.next()?;
    }
    if program == "env" {
        program = words.find(|word| !word.contains('='))?;
    }
    Some(program)
}
