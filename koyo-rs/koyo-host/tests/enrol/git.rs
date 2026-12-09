//! git on the server (`docs/hosts.md` H13): the script installs it where a Linux server has
//! none, with the package manager the system has, as root or through `sudo`, answering yes to
//! it itself, before anything of Koyo's is fetched, and stops where it can't, saying why.

use super::host::Host;
use super::stand_ins::{Koyo, State, User};
use super::{MAKING, SHELLS, linux_said};

const NO_GIT: State = State {
    git: false,
    ..State::LINUX
};

/// What a Linux server's run says when `manager` installs git: the user `koyo` made, git
/// installed, then the rest as a clean server's run says it.
fn installing(manager: &str) -> String {
    linux_said(&format!("{MAKING}Installing git with {manager}…\n"), true)
}

#[test]
fn a_linux_server_without_git_has_apt_get_install_it_through_sudo_and_a_rerun_installs_nothing()
{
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
            ran.as_root("apt-get"),
            [
                "sudo apt-get update",
                "apt-get update",
                "sudo env DEBIAN_FRONTEND=noninteractive apt-get install -y git",
                "apt-get install -y git"
            ],
            "{shell}"
        );

        let again = host.run(&host.facts());
        assert_eq!(
            (again.code, again.err.as_str()),
            (Some(0), ""),
            "{shell}: {again:?}"
        );
        assert_eq!(again.out, linux_said("", false), "{shell}");
        assert!(again.as_root("apt-get").is_empty(), "{shell}: {again:?}");
    }
}

#[test]
fn as_root_each_package_manager_the_script_knows_installs_git_without_sudo() {
    for shell in SHELLS {
        for (manager, calls) in [
            ("apt-get", &["apt-get update", "apt-get install -y git"][..]),
            ("dnf", &["dnf install -y git"][..]),
            ("zypper", &["zypper --non-interactive install git"][..]),
            ("pacman", &["pacman -S --noconfirm git"][..]),
        ] {
            let root = State {
                manager: Some(manager),
                user: User::Root,
                ..NO_GIT
            };
            let host = Host::new("git-root", shell, root);
            let ran = host.run(&host.facts());
            assert_eq!(
                (ran.code, ran.err.as_str()),
                (Some(0), ""),
                "{shell}, {manager}: {ran:?}"
            );
            assert_eq!(ran.out, installing(manager), "{shell}");
            assert_eq!(ran.as_root(manager), calls, "{shell}");
        }
    }
}

#[test]
fn a_server_whose_git_the_script_cant_install_stops_with_its_sentence_before_fetching_koyo() {
    let no_manager = State {
        manager: None,
        koyo: Koyo::Made,
        ..NO_GIT
    };
    let no_rights = State {
        user: User::Unprivileged,
        koyo: Koyo::Made,
        ..NO_GIT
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
            assert!(ran.of(&["curl", "koyo"]).is_empty(), "{shell}: {ran:?}");
            assert!(
                !host.koyo_home().join(".local").exists(),
                "{shell}: nothing installed"
            );
        }
    }
}
