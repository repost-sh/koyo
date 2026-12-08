//! Incus on the server (`docs/cloud.md` 3.1): the script installs it where the server has none,
//! as it installs git (`docs/hosts.md` H13), with the package manager the system has, as root or
//! through `sudo`, with btrfs-progs, which it installs alone where Incus is there without it;
//! starts lxcfs, which the install leaves stopped; and stops where it can't install it, saying
//! why.

use super::host::Host;
use super::stand_ins::{Incus, Koyo, State, User};
use super::{SHELLS, linux_said};

#[test]
fn incus_is_installed_with_each_package_manager_the_script_knows_as_root_and_through_sudo() {
    for shell in SHELLS {
        for (manager, calls) in [
            (
                "apt-get",
                &["apt-get update", "apt-get install incus-base btrfs-progs"][..],
            ),
            ("dnf", &["dnf install incus btrfs-progs"][..]),
            ("zypper", &["zypper install incus btrfs-progs"][..]),
            ("pacman", &["pacman -S incus btrfs-progs"][..]),
        ] {
            for user in [User::Root, User::Person] {
                let state = State {
                    manager: Some(manager),
                    incus: Incus::Missing,
                    user,
                    koyo: Koyo::Ready,
                    ..State::LINUX
                };
                let host = Host::new("incus", shell, state);
                let ran = host.run(&host.facts());
                assert_eq!(
                    (ran.code, ran.err.as_str()),
                    (Some(0), ""),
                    "{shell}, {manager}: {ran:?}"
                );
                assert_eq!(
                    ran.out,
                    linux_said(&format!("Installing Incus with {manager}…\n"), true),
                    "{shell}"
                );
                let expected: Vec<String> = if matches!(user, User::Root) {
                    calls.iter().map(|&call| call.to_owned()).collect()
                } else {
                    (calls.iter())
                        .flat_map(|call| [format!("sudo {call}"), (*call).to_owned()])
                        .collect()
                };
                assert_eq!(ran.as_root(manager), expected, "{shell}");
                assert!(
                    host.kept("lxcfs").is_some(),
                    "{shell}, {manager}: lxcfs runs"
                );

                let again = host.run(&host.facts());
                assert_eq!(again.out, linux_said("", false), "{shell}: {again:?}");
                assert!(
                    again.as_root(manager).is_empty()
                        && !(again.changes().iter()).any(|call| call.contains("lxcfs")),
                    "{shell}, {manager}: {again:?}"
                );
            }
        }
    }
}

#[test]
fn a_server_with_incus_and_without_btrfs_progs_has_it_installed_as_incus_would_be() {
    for shell in SHELLS {
        for (manager, user, calls) in [
            (
                "apt-get",
                User::Person,
                &[
                    "sudo apt-get update",
                    "apt-get update",
                    "sudo apt-get install btrfs-progs",
                    "apt-get install btrfs-progs",
                ][..],
            ),
            ("pacman", User::Root, &["pacman -S btrfs-progs"][..]),
        ] {
            let state = State {
                manager: Some(manager),
                incus: Incus::Alone,
                user,
                koyo: Koyo::Ready,
                ..State::LINUX
            };
            let host = Host::new("btrfs", shell, state);
            let ran = host.run(&host.facts());
            assert_eq!(
                (ran.code, ran.err.as_str()),
                (Some(0), ""),
                "{shell}, {manager}: {ran:?}"
            );
            assert_eq!(
                ran.out,
                linux_said(&format!("Installing btrfs-progs with {manager}…\n"), true),
                "{shell}"
            );
            assert_eq!(ran.as_root(manager), calls, "{shell}");

            let again = host.run(&host.facts());
            assert_eq!(again.out, linux_said("", false), "{shell}: {again:?}");
            assert!(again.as_root(manager).is_empty(), "{shell}: {again:?}");
        }
    }
}

#[test]
fn a_server_whose_incus_the_script_cant_install_stops_with_its_sentence_before_fetching_koyo() {
    let no_manager = State {
        manager: None,
        incus: Incus::Missing,
        koyo: Koyo::Made,
        ..State::LINUX
    };
    let no_rights = State {
        incus: Incus::Missing,
        user: User::Unprivileged,
        koyo: Koyo::Made,
        ..State::LINUX
    };
    for shell in SHELLS {
        for (state, said, why) in [
            (
                no_manager,
                "",
                "Koyo needs Incus on buildbox, and there's no package manager here that has it. \
                 Install Incus, then run this again.",
            ),
            (
                no_rights,
                "Installing Incus with apt-get…\n",
                "Koyo needs Incus on buildbox, and apt-get didn't install it.",
            ),
        ] {
            let host = Host::new("incus-cant", shell, state);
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
