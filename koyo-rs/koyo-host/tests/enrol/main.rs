//! The enrolment script end to end (`docs/remote.md` 8.3): the script `koyo_host::enrol` makes,
//! run as a host's login shell runs the command it makes, under each shell a host's `sh` may be
//! (dash and bash, and a Mac's `sh`), on a host whose home is a folder of its own under the
//! checkout's `target/` and whose programs the script calls are stand-ins first on the `PATH`,
//! then the system's own, less git and the package managers (`stand_ins`). On a Mac the run
//! can't see or touch `/Applications`, so a Koyo installed there is neither kept nor replaced:
//! the script installs into the host's own `~/Applications`.

#![expect(
    clippy::unwrap_used,
    reason = "a test fails loudly at the step that broke"
)]

mod git;
mod host;
#[path = "../support/program.rs"]
mod program;
#[expect(dead_code, reason = "each test crate builds what it needs of these")]
#[path = "../support/release.rs"]
mod release;
#[path = "../support/scratch.rs"]
mod scratch;
mod stand_ins;

use std::path::Path;
use std::process::Command;

use koyo_gateway_control::DEFAULT_PORT;
use koyo_host::enrol::Facts;

use host::Host;
use stand_ins::{Linger, State};

/// The shells a host's `sh` may be, of those here.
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

fn user() -> String {
    let id = Command::new("id").arg("-un").output().unwrap();
    String::from_utf8(id.stdout).unwrap().trim().to_owned()
}

fn join() -> String {
    format!("koyo remote join 100.101.102.103:{DEFAULT_PORT} 4821 9937")
}

/// What a Linux host's run says, from the probe on, once it has the version: fetched or not,
/// then installed, remote access on, lingering if `sudo` was needed, and joined.
fn linux_said(fetched: bool, sudo: bool) -> String {
    let mut said = String::from("Setting up Koyo on buildbox.\n");
    said.push_str(if fetched {
        "Downloading Koyo 0.3.0…\n"
    } else {
        "Koyo 0.3.0 is on buildbox already.\n"
    });
    said.push_str("Koyo 0.3.0 is installed.\nOn at 100.101.102.103.\n");
    if sudo {
        said.push_str("Koyo needs sudo once to keep running after you log out.\n");
    }
    said + "Joined. 2 devices.\n"
}

/// What `koyo remote on` says where only an administrator can let the user linger.
fn until_logout() -> String {
    format!(
        "Koyo can't keep running on buildbox after you log out. An administrator can let it \
         with: sudo loginctl enable-linger {}\n",
        user()
    )
}

#[test]
fn a_clean_linux_host_fetches_installs_lingers_and_joins_and_a_rerun_fetches_nothing() {
    for shell in SHELLS {
        let host = Host::new("linux", shell, State::LINUX);
        let ran = host.run(&host.facts());
        assert_eq!(
            (ran.code, ran.err.as_str()),
            (Some(0), ""),
            "{shell}: {ran:?}"
        );
        assert_eq!(ran.out, linux_said(true, false), "{shell}");
        assert_eq!(
            ran.of(&["curl"]).len(),
            1,
            "{shell}: {:?}",
            ran.of(&["curl"])
        );
        assert!(
            ran.of(&["curl"])[0].contains(&format!(
                "--url {ARTIFACTS}/koyo-0.3.0-x86_64-unknown-linux-gnu.tar.gz"
            )),
            "{shell}"
        );
        assert_eq!(
            ran.of(&["koyo", "loginctl", "sudo"]),
            [
                "koyo install".to_owned(),
                "koyo remote on".to_owned(),
                join()
            ],
            "{shell}: lingering is `koyo remote on`'s"
        );
        let current = host.home().join(".local/share/koyo/current");
        assert_eq!(
            std::fs::read_link(current).unwrap(),
            Path::new("versions/0.3.0")
        );
        assert_eq!(
            host.names(".local/share/koyo/versions"),
            ["0.3.0"],
            "{shell}"
        );

        let again = host.run(&host.facts());
        assert_eq!(
            (again.code, again.err.as_str()),
            (Some(0), ""),
            "{shell}: {again:?}"
        );
        assert_eq!(again.out, linux_said(false, false), "{shell}");
        assert!(again.of(&["curl"]).is_empty(), "{shell}: fetched again");
        assert_eq!(
            again.of(&["koyo"]),
            [
                "koyo install".to_owned(),
                "koyo remote on".to_owned(),
                join()
            ],
            "{shell}"
        );
    }
}

#[test]
fn a_host_that_isnt_one_this_koyo_adds_stops_at_the_probe_with_its_sentence() {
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
            (
                State::MAC,
                |facts| facts.mac = None,
                "The Koyo this came from can't add Macs: it isn't a release.",
            ),
        ] {
            let host = Host::new("probe", shell, state);
            let mut facts = host.facts();
            without(&mut facts);
            let ran = host.run(&facts);
            assert_eq!(ran.code, Some(1), "{shell}: {ran:?}");
            assert_eq!(ran.err, format!("{why}\n"), "{shell}");
            assert_eq!(ran.out, "Setting up Koyo on buildbox.\n", "{shell}");
            assert!(
                ran.of(&["curl", "koyo", "loginctl"]).is_empty(),
                "{shell}: {ran:?}"
            );
            assert!(
                !host.home().join(".local").exists(),
                "{shell}: nothing installed"
            );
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
        assert!(ran.of(&["koyo"]).is_empty(), "{shell}: {ran:?}");
        assert!(
            host.names(".local/share/koyo/versions").is_empty(),
            "{shell}"
        );
        assert!(
            !host.home().join(".local/share/koyo/current").exists(),
            "{shell}"
        );
    }
}

#[test]
fn lingering_takes_sudo_once_where_the_user_may_not_and_without_it_the_host_doesnt_join() {
    let needs_sudo = State {
        linger: Linger::Sudo,
        ..State::LINUX
    };
    let no_sudo = State {
        linger: Linger::Nobody,
        ..State::LINUX
    };
    let user = user();
    for shell in SHELLS {
        let host = Host::new("sudo", shell, needs_sudo);
        let ran = host.run(&host.facts());
        assert_eq!(
            (ran.code, ran.err.clone()),
            (Some(0), until_logout()),
            "{shell}: {ran:?}"
        );
        assert_eq!(ran.out, linux_said(true, true), "{shell}");
        assert_eq!(
            ran.of(&["sudo", "koyo"]),
            [
                "koyo install".to_owned(),
                "koyo remote on".to_owned(),
                format!("sudo loginctl enable-linger {user}"),
                join()
            ],
            "{shell}"
        );

        let host = Host::new("no-sudo", shell, no_sudo);
        let ran = host.run(&host.facts());
        assert_eq!(ran.code, Some(1), "{shell}: {ran:?}");
        assert_eq!(ran.err, until_logout(), "{shell}");
        assert_eq!(
            ran.of(&["koyo"]),
            ["koyo install", "koyo remote on"],
            "{shell}: no join"
        );

        let lingering = State {
            linger: Linger::On,
            ..State::LINUX
        };
        let host = Host::new("lingering", shell, lingering);
        let ran = host.run(&host.facts());
        assert_eq!(ran.code, Some(0), "{shell}: {ran:?}");
        assert!(
            ran.of(&["loginctl", "sudo"]).is_empty(),
            "{shell}: the script asks logind nothing itself: {ran:?}"
        );
    }
}

#[test]
fn a_mac_that_has_koyo_signed_as_this_one_keeps_it_and_joins() {
    for shell in SHELLS {
        let host = Host::new("mac-kept", shell, State::MAC);
        let calls = host.root.join("calls");
        stand_ins::app(&host.home().join("Applications/Koyo.app"), &calls);
        let ran = host.run(&host.facts());
        assert_eq!(
            (ran.code, ran.err.as_str()),
            (Some(0), ""),
            "{shell}: {ran:?}"
        );
        assert_eq!(
            ran.out,
            format!(
                "Setting up Koyo on buildbox.\nKoyo is in {}/Applications already.\nOn at \
                 100.101.102.103.\nJoined. 2 devices.\n",
                host.home().display()
            ),
            "{shell}"
        );
        assert!(ran.of(&["curl", "hdiutil"]).is_empty(), "{shell}: {ran:?}");
        assert_eq!(
            ran.of(&["codesign"]),
            [format!(
                "codesign --verify --strict --deep -R={REQUIREMENT} {}/Applications/Koyo.app",
                host.home().display()
            )],
            "{shell}"
        );
        assert_eq!(ran.of(&["koyo"]), [join()], "{shell}");
    }
}

#[test]
fn a_mac_without_koyo_fetches_the_image_and_takes_it_only_when_it_is_signed_as_this_one() {
    let nobody_at_the_screen = State {
        screen: false,
        ..State::MAC
    };
    for shell in SHELLS {
        let host = Host::new("mac-fetch", shell, nobody_at_the_screen);
        let ran = host.run(&host.facts());
        assert_eq!(
            (ran.code, ran.err.as_str()),
            (Some(0), ""),
            "{shell}: {ran:?}"
        );
        assert_eq!(
            ran.out,
            "Setting up Koyo on buildbox.\nDownloading Koyo 0.3.1…\nOn at 100.101.102.103.\n\
             Joined. 2 devices.\nAfter a restart, this Mac stays offline until you log in to it \
             over SSH.\n",
            "{shell}"
        );
        let curls = ran.of(&["curl"]);
        assert!(
            curls[0].contains(&format!("--url {FEED}")),
            "{shell}: {curls:?}"
        );
        assert!(
            curls[1].contains("--max-filesize 17 ")
                && curls[1]
                    .ends_with("--url https://releases.test/aarch64-apple-darwin/Koyo-0.3.1.dmg"),
            "{shell}: {curls:?}"
        );
        let checks = ran.of(&["codesign"]);
        assert!(
            checks[0].starts_with(&format!("codesign --verify --strict -R={REQUIREMENT} "))
                && checks[0].ends_with("/Koyo.dmg"),
            "{shell}: {checks:?}"
        );
        assert!(
            checks[1].starts_with(&format!(
                "codesign --verify --strict --deep -R={REQUIREMENT} "
            )) && checks[1].ends_with("/Koyo.app"),
            "{shell}: {checks:?}"
        );
        assert_eq!(ran.of(&["koyo"]), [join()], "{shell}");
        assert_eq!(
            host.names("Applications"),
            ["Koyo.app"],
            "{shell}: nothing left beside it"
        );
        assert!(
            host.home()
                .join("Applications/Koyo.app/Contents/MacOS/koyo")
                .is_file()
        );

        let host = Host::new("mac-tampered", shell, State::MAC);
        std::fs::write(
            host.root.join("release/Koyo-0.3.1.dmg"),
            "tampered koyo img",
        )
        .unwrap();
        let ran = host.run(&host.facts());
        assert_eq!(ran.code, Some(1), "{shell}: {ran:?}");
        assert_eq!(ran.err, "The download isn't Koyo's.\n", "{shell}");
        let attached = ran.of(&["hdiutil"]);
        assert!(
            attached
                .iter()
                .all(|call| !call.starts_with("hdiutil attach")),
            "{shell}: {attached:?}"
        );
        assert!(ran.of(&["koyo"]).is_empty(), "{shell}");
        assert!(
            host.names("Applications").is_empty(),
            "{shell}: nothing left"
        );
    }
}
