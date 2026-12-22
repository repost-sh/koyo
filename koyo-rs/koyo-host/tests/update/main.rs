//! `koyo update` against an install in a folder of its own under the checkout's `target/`
//! (`docs/remote.md` 7.6): a release served from a folder in place of HTTPS, its artifact made
//! here, holding stand-ins for the two programs; a service manager of the tests' own
//! (`koyo_daemon::service::fake`), whose jobs' daemons are sockets that listen; and, where a
//! test needs them, a terminal daemon of this crate's program and a stand-in agent host. A Unix
//! socket's path holds about a hundred bytes and the checkout's takes most of them, so the
//! folder goes by a few digits of a hash.

#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "a test fails loudly at the step that broke"
)]
#[expect(dead_code, reason = "each test crate builds what it needs of these")]
#[path = "../support/daemons.rs"]
mod daemons;
#[path = "../support/program.rs"]
mod program;
#[path = "../support/release.rs"]
mod release;
#[path = "../support/scratch.rs"]
mod scratch;
mod stand_ins;
#[expect(dead_code, reason = "each test crate builds what it needs of these")]
#[path = "../support/terminals.rs"]
mod terminals;

use std::path::{Path, PathBuf};
use std::process::Command;

use koyo_agent::model::Status;
use koyo_daemon::service::fake::{Fake, Runs};
use koyo_daemon::service::{self, OwnJob};
use koyo_gateway_control::update::{Daemon, Outcome, Step};
use koyo_host::blocking::Blocking;
use koyo_host::daemons::{All, Machine};
use koyo_place::Site;
use koyo_host::install::Root;
use koyo_host::update::{self, Halt, Update};
use koyo_term_control::TermDir;

use release::programs;
use scratch::scratch;
use stand_ins::{Folder, agent_host, thread};

const PROGRAM: &str = env!("CARGO_BIN_EXE_koyo-host");
const RELEASE: &str = env!("CARGO_PKG_VERSION");
/// Where the release is said to be.
const ADDRESS: &str = "https://releases.test/v0.2.0";
/// The commits 0.1.0 and 0.2.0 were built from.
const OLD_COMMIT: &str = "1111111111111111111111111111111111111111";
const NEW_COMMIT: &str = "2222222222222222222222222222222222222222";

/// The folder Koyo 0.1.0 is installed in.
fn old_build() -> String {
    koyo_host::install::folder("0.1.0", OLD_COMMIT)
}

/// The folder Koyo 0.2.0 is installed in.
fn new_build() -> String {
    koyo_host::install::folder("0.2.0", NEW_COMMIT)
}

/// An install of Koyo 0.1.0, its data folder and home, the release of 0.2.0, and the service
/// manager of its daemons' jobs. Removed when dropped, with the terminal daemon it started and
/// every terminal it opened there.
struct Host {
    root: PathBuf,
    daemons: All,
    manager: Fake,
    release: Folder,
    terminals: Option<TermDir>,
}

impl Host {
    fn new(name: &str) -> Host {
        let root = scratch(name);
        for folder in ["d", "h", "r", "j"] {
            std::fs::create_dir_all(root.join(folder)).unwrap();
        }
        let install = Root::at(root.join("i"));
        let old = install.version(&old_build());
        programs(&old, &old_build());
        std::os::unix::fs::symlink(Path::new("versions").join(old_build()), install.current())
            .unwrap();
        let daemons = All::run_by(
            &root.join("d"),
            &install.current().join("koyo"),
            &install.current().join("koyo-agent-host"),
            &Site {
                incus: root.join("incus.sock"),
                ..Site::server()
            },
            Machine::THIS,
        )
        .unwrap();
        let mut manager = Fake::new(root.join("j"), root.join("l"), true);
        for daemon in All::ALL {
            manager = manager.running(daemons.dir(daemon), Runs::Socket(All::version(daemon)));
        }
        let release = Folder::at(&root.join("r"));
        Host {
            root,
            daemons,
            manager,
            release,
            terminals: None,
        }
    }

    fn install(&self) -> Root {
        Root::at(self.root.join("i"))
    }

    /// Publishes 0.2.0's artifact for this processor: its SHA-256 and what it weighs.
    fn publish(&self) -> (String, u64) {
        let made = self.root.join("made");
        programs(&made, &new_build());
        let name = update::artifact("0.2.0", std::env::consts::ARCH);
        release::artifact(&made, &self.root.join("r").join(name))
    }

    /// Registers the jobs of `which` with the manager.
    fn register(&self, which: &[Daemon]) {
        for daemon in which {
            let job = self.daemons.job(*daemon).unwrap();
            job.register(&self.manager).unwrap();
        }
        self.manager.end_all();
        self.manager.ran();
    }

    /// The daemons the manager ran since this was last asked, in order: each restarted, or
    /// started as its job was registered.
    fn restarted(&self) -> Vec<Daemon> {
        let runs = ["restart", "kickstart", "bootstrap", "start"];
        (self.manager.ran().iter())
            .filter(|command| {
                let verb = command.split(' ').find(|word| !word.starts_with("--"));
                verb.is_some_and(|verb| runs.contains(&verb))
            })
            .filter_map(|command| {
                (All::ALL.into_iter())
                    .find(|daemon| command.contains(&service::label(self.daemons.dir(*daemon))))
            })
            .collect()
    }

    /// `koyo update` asked `words`: what it said, and how it ended.
    fn update(&self, words: &[&str]) -> (String, Result<(), Halt>) {
        let asked = update::parse(words.iter().map(|word| (*word).to_owned())).unwrap();
        let install = self.install();
        let update = Update::new(
            &install,
            &self.daemons,
            &self.manager,
            &self.release,
            RELEASE,
        );
        let mut out = Vec::new();
        let ran = update.run(&asked, &mut out, Blocking::lent());
        (String::from_utf8(out).unwrap(), ran)
    }

    /// The update `words` ask, as a value: each step it told, and how it ended.
    fn steps(&self, words: &[&str]) -> (Vec<Step>, Outcome) {
        let request = update::parse(words.iter().map(|word| (*word).to_owned())).unwrap();
        let install = self.install();
        let update = Update::new(
            &install,
            &self.daemons,
            &self.manager,
            &self.release,
            RELEASE,
        );
        let mut steps = Vec::new();
        let outcome = update.update(&request, &mut |step| steps.push(step), Blocking::lent());
        (steps, outcome)
    }

    /// The version `current` names.
    fn running(&self) -> String {
        self.install().running(Blocking::lent()).unwrap().unwrap()
    }

    /// The names in the install's `versions` folder.
    fn versions(&self) -> Vec<String> {
        names(&self.install().versions())
    }

    /// Starts the terminal daemon of the data folder, and opens a terminal in it whose process
    /// runs a while.
    fn run_terminal(&mut self) {
        let terminals = self.daemons.terminals();
        let mut termd = Command::new(PROGRAM);
        termd
            .arg("termd")
            .env("KOYO_DATA_DIR", self.root.join("d"))
            .env("HOME", self.root.join("h"))
            .env("SHELL", "/bin/sh");
        terminals::start(&terminals, termd);
        terminals::open(&terminals, &self.root.join("h"));
        self.terminals = Some(terminals);
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        if let Some(terminals) = &self.terminals {
            daemons::end_terminals(terminals);
        }
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn names(folder: &Path) -> Vec<String> {
    let mut names: Vec<String> = (std::fs::read_dir(folder).unwrap())
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

#[test]
fn an_update_puts_the_release_in_place_and_restarts_the_registered_daemons_the_gateway_last() {
    let host = Host::new("update-whole");
    let (sha256, bytes) = host.publish();
    host.register(&[Daemon::Gateway, Daemon::Terminals, Daemon::Workspace]);
    let bytes = bytes.to_string();

    let (said, ran) = host.update(&["0.2.0", NEW_COMMIT, ADDRESS, &sha256, &bytes]);
    assert_eq!(ran, Ok(()), "{said}");
    assert_eq!(
        said,
        "Downloading Koyo 0.2.0\nDownloaded 100%.\nKoyo 0.2.0 is installed.\nRestarting the \
         terminal daemon\nRestarting the workspace service\nRestarting the gateway\n"
    );
    assert_eq!(
        host.release.asked(),
        [format!(
            "{ADDRESS}/koyo-0.2.0-{}-unknown-linux-gnu.tar.gz",
            std::env::consts::ARCH
        )]
    );
    assert_eq!(
        host.restarted(),
        [Daemon::Terminals, Daemon::Workspace, Daemon::Gateway]
    );
    assert_eq!(host.running(), new_build());
    assert_eq!(host.versions(), [old_build(), new_build()]);
    assert_eq!(
        names(&host.install().version(&new_build())),
        ["editor-server", "koyo", "koyo-agent-host"],
        "the download is gone"
    );

    let (said, ran) = host.update(&["0.2.0", NEW_COMMIT, ADDRESS, &sha256, &bytes]);
    assert_eq!(
        (said.as_str(), ran),
        ("Koyo 0.2.0 is already installed.\n", Ok(()))
    );
    assert!(host.release.asked().is_empty(), "nothing fetched again");
    assert!(host.restarted().is_empty(), "nothing restarted again");
}

#[test]
fn a_download_that_isnt_the_releases_changes_nothing() {
    let host = Host::new("update-refused");
    let (sha256, bytes) = host.publish();
    host.register(&[Daemon::Terminals, Daemon::Gateway]);
    let other = "0".repeat(64);
    let more = (bytes + 1).to_string();
    let less = (bytes - 1).to_string();
    let bytes = bytes.to_string();
    for (words, why) in [
        (
            ["0.2.0", NEW_COMMIT, ADDRESS, other.as_str(), bytes.as_str()],
            "The download isn't Koyo's: its SHA-256 isn't the release's.".to_owned(),
        ),
        (
            ["0.2.0", NEW_COMMIT, ADDRESS, sha256.as_str(), more.as_str()],
            format!(
                "The download isn't Koyo's: it weighs {bytes} bytes, and the release's {more}."
            ),
        ),
        (
            ["0.2.0", NEW_COMMIT, ADDRESS, sha256.as_str(), less.as_str()],
            "Can't reach the release: more came than the release weighs.".to_owned(),
        ),
    ] {
        let (said, ran) = host.update(&words);
        assert_eq!(ran, Err(Halt::Failed(why)), "{said}");
        assert_eq!(host.running(), old_build());
        assert_eq!(
            host.versions(),
            [old_build()],
            "nothing is left of the download"
        );
        assert!(host.restarted().is_empty());
    }
}

#[test]
fn an_update_holds_while_a_terminal_runs_unless_told_to_end_it() {
    let mut host = Host::new("update-terminals");
    let (sha256, bytes) = host.publish();
    let bytes = bytes.to_string();
    host.run_terminal();

    let (said, ran) = host.update(&["0.2.0", NEW_COMMIT, ADDRESS, &sha256, &bytes]);
    let home = host.root.join("h");
    assert_eq!(
        ran,
        Err(Halt::Held(format!(
            "Updating Koyo ends the terminals running here:\n  /bin/sleep 60  {}\nAdd \
             --end-terminals to go ahead.",
            home.display()
        )))
    );
    assert_eq!(said, "");
    assert!(
        host.release.asked().is_empty(),
        "nothing is fetched while it holds"
    );
    assert_eq!(host.running(), old_build());

    let (_, ran) = host.update(&["0.2.0", NEW_COMMIT, ADDRESS, &sha256, &bytes, "--end-terminals"]);
    assert_eq!(ran, Ok(()));
    assert_eq!(host.running(), new_build());
}

#[test]
fn an_update_holds_while_a_chat_is_at_work_and_not_for_one_done() {
    let host = Host::new("update-chats");
    let (sha256, bytes) = host.publish();
    let bytes = bytes.to_string();
    let threads = vec![
        thread("Fix the login", Status::Working),
        thread("Rename the crate", Status::Idle),
    ];
    let serving = agent_host(host.daemons.agent_host().dir(), threads);

    let (_, ran) = host.update(&["0.2.0", NEW_COMMIT, ADDRESS, &sha256, &bytes]);
    serving.stop();
    assert_eq!(
        ran,
        Err(Halt::Held(
            "Updating Koyo ends the chats at work here:\n  Fix the login\nAdd --end-terminals to \
             go ahead."
                .to_owned()
        ))
    );
    assert_eq!(host.running(), old_build());

    let done = vec![thread("Done", Status::Idle)];
    let serving = agent_host(host.daemons.agent_host().dir(), done);
    let (said, ran) = host.update(&["0.2.0", NEW_COMMIT, ADDRESS, &sha256, &bytes]);
    serving.stop();
    assert_eq!(ran, Ok(()), "{said}");
}

#[test]
fn an_update_as_a_value_tells_each_step_and_ends_with_what_came_of_it() {
    let host = Host::new("update-values");
    let (sha256, bytes) = host.publish();
    host.register(&[Daemon::Terminals, Daemon::Gateway]);
    host.manager.end_all();
    let weighs = bytes.to_string();
    let words = ["0.2.0", NEW_COMMIT, ADDRESS, &sha256, &weighs];

    let (steps, outcome) = host.steps(&words);
    assert_eq!(outcome, Outcome::Updated);
    assert_eq!(
        steps,
        [
            Step::Downloading {
                received: 0,
                of: bytes
            },
            Step::Downloading {
                received: bytes,
                of: bytes
            },
            Step::Checking,
            Step::Unpacking,
            Step::Installing,
            Step::Installed,
            Step::Restarting(Daemon::Terminals),
            Step::Restarting(Daemon::Gateway),
        ]
    );
    assert_eq!(host.restarted(), [Daemon::Terminals, Daemon::Gateway]);
    assert_eq!(host.steps(&words), (Vec::new(), Outcome::Current));

    let mut steps = Vec::new();
    let restarted = update::restart_from_gateway(
        &host.daemons,
        &host.manager,
        &mut |step| steps.push(step),
        Blocking::lent(),
    );
    let gateway = OwnJob::of(host.daemons.gateway().dir());
    assert_eq!(restarted, Ok(Some(gateway)));
    assert_eq!(
        steps,
        [
            Step::Restarting(Daemon::Terminals),
            Step::Restarting(Daemon::Gateway)
        ],
        "the restart alone from the gateway's process, as a Mac's updater has it"
    );
    assert_eq!(
        host.restarted(),
        [Daemon::Terminals],
        "the gateway's process restarted its own job before it could say it updated"
    );
    let own = OwnJob::of(host.daemons.gateway().dir());
    own.restart(&host.manager).unwrap();
    assert_eq!(host.restarted(), [Daemon::Gateway]);
}
