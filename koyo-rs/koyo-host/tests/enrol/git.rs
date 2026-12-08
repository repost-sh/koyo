//! git on the host (`docs/hosts.md` H13): the script installs it where a Linux host has none,
//! with the package manager the system has, as root or through `sudo`, before anything of
//! Koyo's is fetched, and stops where it can't, saying why: a Mac's comes only from a window at
//! its screen.

use super::host::Host;
use super::stand_ins::{Git, Linger, State, User};
use super::{SHELLS, linux_said};

const NO_GIT: State = State {
    git: Git::Missing {
        manager: Some("apt-get"),
    },
    ..State::LINUX
};

/// What a Linux host's run says when `manager` installs git: after the probe, then the rest as
/// a clean host's run says it.
fn installing(manager: &str) -> String {
    let said = linux_said(true, false);
    let (probe, rest) = said.split_at(said.find('\n').unwrap() + 1);
    format!("{probe}Installing git with {manager}…\n{rest}")
}

#[test]
fn a_linux_host_without_git_has_apt_get_install_it_through_sudo_and_a_rerun_installs_nothing() {
    for shell in SHELLS {
        let host = Host::new("git-apt", shell, NO_GIT);
        let ran = host.run(&host.facts());
        assert_eq!(
            (ran.code, ran.err.as_str()),
            (Some(0), ""),
            "{shell}: {ran:?}"
        );
        assert_eq!(ran.out, installing("apt-get"), "{shell}");
        assert_eq!(
            ran.of(&["sudo", "apt-get"]),
            [
                "sudo apt-get update",
                "apt-get update",
                "sudo apt-get install git",
                "apt-get install git"
            ],
            "{shell}"
        );

        let again = host.run(&host.facts());
        assert_eq!(
            (again.code, again.err.as_str()),
            (Some(0), ""),
            "{shell}: {again:?}"
        );
        assert_eq!(again.out, linux_said(false, false), "{shell}");
        assert!(
            again.of(&["sudo", "apt-get"]).is_empty(),
            "{shell}: {again:?}"
        );
    }
}

#[test]
fn as_root_each_package_manager_the_script_knows_installs_git_without_sudo() {
    for shell in SHELLS {
        for (manager, calls) in [
            ("apt-get", &["apt-get update", "apt-get install git"][..]),
            ("dnf", &["dnf install git"][..]),
            ("zypper", &["zypper install git"][..]),
            ("pacman", &["pacman -S git"][..]),
        ] {
            let root = State {
                git: Git::Missing {
                    manager: Some(manager),
                },
                user: User::Root,
                ..State::LINUX
            };
            let host = Host::new("git-root", shell, root);
            let ran = host.run(&host.facts());
            assert_eq!(
                (ran.code, ran.err.as_str()),
                (Some(0), ""),
                "{shell}, {manager}: {ran:?}"
            );
            assert_eq!(ran.out, installing(manager), "{shell}");
            assert_eq!(ran.of(&["sudo", manager]), calls, "{shell}");
        }
    }
}

#[test]
fn a_host_whose_git_the_script_cant_install_stops_with_its_sentence_before_fetching_koyo() {
    let no_manager = State {
        git: Git::Missing { manager: None },
        ..State::LINUX
    };
    let no_rights = State {
        linger: Linger::Nobody,
        ..NO_GIT
    };
    let mac = State {
        git: Git::Missing { manager: None },
        ..State::MAC
    };
    for shell in SHELLS {
        for (state, said, why) in [
            (
                no_manager,
                "",
                "Koyo needs git on buildbox, and there's no package manager here it knows. \
                 Install git, then run this again.",
            ),
            (
                no_rights,
                "Installing git with apt-get…\n",
                "Koyo needs git on buildbox, and apt-get didn't install it.",
            ),
            (
                mac,
                "",
                "Koyo needs git on buildbox, and macOS installs it only at the Mac's screen: run \
                 xcode-select --install there, then run this again.",
            ),
        ] {
            let host = Host::new("git-cant", shell, state);
            let ran = host.run(&host.facts());
            assert_eq!(ran.code, Some(1), "{shell}: {ran:?}");
            assert_eq!(ran.err, format!("{why}\n"), "{shell}");
            assert_eq!(
                ran.out,
                format!("Setting up Koyo on buildbox.\n{said}"),
                "{shell}"
            );
            assert!(
                ran.of(&["curl", "koyo", "hdiutil"]).is_empty(),
                "{shell}: {ran:?}"
            );
            assert!(
                !host.home().join(".local").exists() && host.names("Applications").is_empty(),
                "{shell}: nothing installed"
            );
        }
    }
}
