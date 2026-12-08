//! A host for the script's run: its home and stand-ins, the release they serve, and how a run
//! went.

use std::path::PathBuf;
use std::process::Command;

use koyo_host::enrol::{self, Artifact, Facts, Linux, Mac};

use super::stand_ins::{self, State};
use super::{ARTIFACTS, FEED, REQUIREMENT, SANDBOX, release, scratch};

/// A host: its home, its stand-ins, the release they serve, and the log of what was called.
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
        let calls = root.join("calls");
        stand_ins::programs(&root.join("made"), "0.3.0", &calls, state.linger);
        let (sha256, bytes) = release::artifact(
            &root.join("made"),
            &root.join("release/koyo-0.3.0-x86_64-unknown-linux-gnu.tar.gz"),
        );
        stand_ins::app(&root.join("app/Koyo.app"), &calls);
        std::fs::write(root.join("release/Koyo-0.3.1.dmg"), "signed koyo image").unwrap();
        std::fs::write(
            root.join("release/feed.json"),
            "{\n  \"version\": \"0.3.1\",\n  \"minimum_macos\": \"14.0\",\n  \"bytes\": 17\n}\n",
        )
        .unwrap();
        let bin = root.join("bin");
        let (release, app) = (root.join("release"), root.join("app/Koyo.app"));
        stand_ins::write(&bin, state, &calls, &release, &app, shell);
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

    pub fn home(&self) -> PathBuf {
        self.root.join("h")
    }

    pub fn facts(&self) -> Facts {
        Facts {
            version: "0.3.0".to_owned(),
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

    /// Runs the script with `facts` as `ssh` has the host's login shell run its command, its
    /// stand-ins first on the `PATH`, then the system's own programs it has.
    pub fn run(&self, facts: &Facts) -> Ran {
        let command = enrol::command(&enrol::script(facts).unwrap());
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
            .arg("-c")
            .arg(command)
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

    /// The names in `folder` under the home.
    pub fn names(&self, folder: &str) -> Vec<String> {
        let mut names: Vec<String> = match std::fs::read_dir(self.home().join(folder)) {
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
}
