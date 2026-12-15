//! The enrolment script end to end (`docs/remote.md` 8.3, `docs/cloud.md` 3.1): the script
//! `koyo_host::enrol` makes, run as a server's login shell runs the command it makes, under each
//! shell a server's `sh` may be (dash and bash, and a Mac's `sh`), on a server whose homes, the
//! user SSH signs in as's and the user `koyo`'s, are folders of its own under the checkout's
//! `target/` and whose programs the script calls are stand-ins first on the `PATH`, then the
//! system's own, less git, Incus, btrfs-progs, the package managers and the firewalls
//! (`stand_ins`). On a Mac the run can't see or touch `/Applications`, so the Mac steps the
//! script still carries, frozen, could never reach the Koyo installed there.

#![expect(
    clippy::unwrap_used,
    reason = "a test fails loudly at the step that broke"
)]

mod firewall;
mod git;
mod host;
mod incus;
mod koyo;
#[path = "../support/program.rs"]
mod program;
#[expect(dead_code, reason = "each test crate builds what it needs of these")]
#[path = "../support/release.rs"]
mod release;
#[path = "../support/scratch.rs"]
mod scratch;
mod stand_ins;

use std::path::Path;

use koyo_gateway_control::DEFAULT_PORT;
use koyo_host::enrol::Facts;

use host::Host;
use stand_ins::{NODE, PERSON, State, UID, User};

/// The shells a server's `sh` may be, of those here.
const SHELLS: &[&str] = if cfg!(target_os = "macos") {
    &["/bin/sh", "/bin/bash", "/bin/dash"]
} else {
    &["/bin/dash", "/bin/bash"]
};
/// What a Mac's run may not read or write.
const SANDBOX: &str =
    "(version 1)(allow default)(deny file-read* file-write* (subpath \"/Applications\"))";
const REQUIREMENT: &str = "identifier \"codes.koyo.desktop\" and anchor apple generic";
const FEED: &str = "https://releases.test/aarch64-apple-darwin/feed.json";
const ARTIFACTS: &str = "https://releases.test/linux/v0.3.0";
/// The commit the release was built from.
const COMMIT: &str = "3a1f2b3c3a1f2b3c3a1f2b3c3a1f2b3c3a1f2b3c";
/// The folder the build is installed in, under `versions`.
const BUILD: &str = "0.3.0-3a1f2b3c3a1f2b3c3a1f2b3c3a1f2b3c3a1f2b3c";
/// What the script says as it makes the user `koyo`.
const MAKING: &str = "Making the user koyo, which Koyo runs as on buildbox\n";

fn join() -> String {
    format!("koyo remote join 100.101.102.103:{DEFAULT_PORT} 4821 9937")
}

/// What a Linux server's run says: that it sets up, then `done`, what it made and installed a
/// line each, then the release fetched or found, installed, remote access on, and joined.
fn linux_said(done: &str, fetched: bool) -> String {
    let mut said = format!("Setting up Koyo on buildbox.\n{done}");
    said.push_str(if fetched {
        "Downloading Koyo 0.3.0\n"
    } else {
        "This build of Koyo 0.3.0 is on buildbox already.\n"
    });
    said + "Koyo 0.3.0 is installed.\nOn at 100.101.102.103.\nJoined. 2 devices.\n"
}

/// The start of the call that runs the script again as the user `koyo`, as `switch` logs it
/// (`sudo -u koyo` or `runuser -u koyo --`): `koyo`'s environment of its own, then `sh` given the
/// script, which ends ` koyo`.
fn hand_over(host: &Host, switch: &str) -> String {
    format!(
        "{switch} env -i HOME={} USER=koyo LOGNAME=koyo SHELL=/bin/bash PATH={}:{} \
         XDG_RUNTIME_DIR=/run/user/{UID} sh -c eval \"$(printf %s \"$0\" | base64 -d)\" ",
        host.koyo_home().display(),
        host.root.join("bin").display(),
        host.root.join("system").display()
    )
}

/// Whether `call` runs the script again as `koyo` through `switch`.
fn hands_over(host: &Host, call: &str, switch: &str) -> bool {
    call.starts_with(&hand_over(host, switch)) && call.ends_with(" koyo")
}

#[test]
fn a_clean_linux_server_makes_koyo_installs_koyo_as_it_and_a_rerun_changes_nothing() {
    for shell in SHELLS {
        let host = Host::new("linux", shell, State::LINUX);
        let ran = host.run(&host.facts());
        assert_eq!(
            (ran.code, ran.err.as_str()),
            (Some(0), ""),
            "{shell}: {ran:?}"
        );
        assert_eq!(ran.out, linux_said(MAKING, true), "{shell}");
        let curls = ran.of(&["curl"]);
        assert!(
            curls.len() == 1
                && curls[0].contains(&format!(
                    "--url {ARTIFACTS}/koyo-0.3.0-x86_64-unknown-linux-gnu.tar.gz"
                )),
            "{shell}: {curls:?}"
        );
        let sudo = ran.of(&["sudo"]);
        assert!(
            hands_over(&host, sudo.last().unwrap(), "sudo -u koyo"),
            "{shell}: {sudo:?}"
        );
        assert!(ran.of(&["apt-get"]).is_empty(), "{shell}: Incus is there");
        assert_eq!(
            ran.of(&["koyo"]),
            ["koyo install", "koyo remote on", join().as_str()],
            "{shell}"
        );
        let current = host.koyo_home().join(".local/share/koyo/current");
        assert_eq!(
            std::fs::read_link(current).unwrap(),
            Path::new("versions").join(BUILD)
        );
        assert_eq!(
            host.names(".local/share/koyo/versions"),
            [BUILD],
            "{shell}"
        );
        assert!(
            !host.home().join(".local").exists(),
            "{shell}: nothing of Koyo's in the home of the user SSH signs in as"
        );

        let again = host.run(&host.facts());
        assert_eq!(
            (again.code, again.err.as_str()),
            (Some(0), ""),
            "{shell}: {again:?}"
        );
        assert_eq!(again.out, linux_said("", false), "{shell}");
        let changes = again.changes();
        assert!(
            hands_over(&host, changes[0], "sudo -u koyo"),
            "{shell}: {changes:?}"
        );
        assert_eq!(
            changes[1..],
            ["koyo install", "koyo remote on", join().as_str()],
            "{shell}: every step but Koyo's own changes nothing again"
        );
    }
}

#[test]
fn a_server_that_isnt_one_this_koyo_adds_stops_at_the_probe_with_its_sentence() {
    let no_systemd = State {
        systemd: false,
        ..State::LINUX
    };
    let no_tailscale = State {
        tailscale: false,
        ..State::LINUX
    };
    let old_glibc = State {
        glibc: Some("2.31"),
        ..State::LINUX
    };
    let musl = State {
        glibc: None,
        ..State::LINUX
    };
    let arm32 = State {
        machine: "armv7l",
        ..State::LINUX
    };
    let whole: fn(&mut Facts) = |_| {};
    for shell in SHELLS {
        for (state, without, why) in [
            (
                no_systemd,
                whole,
                "buildbox doesn't run systemd, so Koyo can't keep running on it.",
            ),
            (no_tailscale, whole, "Tailscale isn't running here."),
            (
                old_glibc,
                whole,
                "Koyo needs glibc 2.36 or later, and buildbox has 2.31.",
            ),
            (
                musl,
                whole,
                "Koyo needs glibc 2.36 or later, which buildbox doesn't have.",
            ),
            (arm32, whole, "Koyo doesn't run on armv7l processors."),
            (
                State::LINUX,
                |facts| facts.linux = None,
                "The Koyo this came from can't add Linux hosts: it carries no Koyo for Linux.",
            ),
        ] {
            let host = Host::new("probe", shell, state);
            let mut facts = host.facts();
            without(&mut facts);
            let ran = host.run(&facts);
            assert_eq!(ran.code, Some(1), "{shell}: {ran:?}");
            assert_eq!(ran.err, format!("{why}\n"), "{shell}");
            assert_eq!(ran.out, "Setting up Koyo on buildbox.\n", "{shell}");
            assert!(ran.changes().is_empty(), "{shell}: {ran:?}");
            assert!(!host.koyo_home().exists(), "{shell}: nothing made");
        }
    }
}

#[test]
fn a_mac_and_a_koyo_of_an_earlier_add_host_each_stop_with_their_sentence_changing_nothing() {
    let mac = State {
        system: "Darwin",
        machine: "arm64",
        ..State::LINUX
    };
    let as_root = State {
        user: User::Root,
        ..State::LINUX
    };
    let earlier_add_host = |user: &str| {
        format!(
            "buildbox already runs Koyo as {user}, from an earlier Add Host. Remove it there \
             (~/.local/share/koyo/current/koyo remote remove {NODE}), then run this again."
        )
    };
    for shell in SHELLS {
        for (state, earlier, why) in [
            (
                mac,
                false,
                "buildbox is a Mac. Koyo's cloud runs on Linux servers.".to_owned(),
            ),
            (State::LINUX, true, earlier_add_host(PERSON.0)),
            (as_root, true, earlier_add_host("root")),
        ] {
            let mut host = Host::new("stops", shell, state);
            if earlier {
                host = host.with_earlier_koyo();
            }
            let ran = host.run(&host.facts());
            assert_eq!(ran.code, Some(1), "{shell}: {ran:?}");
            assert_eq!(ran.err, format!("{why}\n"), "{shell}");
            assert_eq!(ran.out, "Setting up Koyo on buildbox.\n", "{shell}");
            assert!(ran.changes().is_empty(), "{shell}: {ran:?}");
            assert!(
                !host.koyo_home().exists() && host.kept("koyo").is_none(),
                "{shell}: no user koyo"
            );
            assert!(!host.home().join(".local").exists(), "{shell}");
        }
    }
}

#[test]
fn a_download_whose_hash_isnt_the_releases_is_refused_and_removed() {
    for shell in SHELLS {
        let host = Host::new("hash", shell, State::LINUX);
        let mut facts = host.facts();
        if let Some(linux) = &mut facts.linux {
            linux.x86_64.sha256 = "0".repeat(64);
        }
        let ran = host.run(&facts);
        assert_eq!(ran.code, Some(1), "{shell}: {ran:?}");
        assert_eq!(ran.err, "The download isn't Koyo's.\n", "{shell}");
        let output = format!(
            "--output {}/.local/share/koyo/versions/{BUILD}.partial/download.tar.gz ",
            host.koyo_home().display()
        );
        assert!(
            ran.of(&["curl"])[0].contains(&output),
            "{shell}: fetched into koyo's home: {ran:?}"
        );
        assert!(ran.of(&["koyo"]).is_empty(), "{shell}: {ran:?}");
        assert!(
            host.names(".local/share/koyo/versions").is_empty(),
            "{shell}"
        );
        assert!(
            !host
                .koyo_home()
                .join(".local/share/koyo/current")
                .exists(),
            "{shell}"
        );
    }
}
