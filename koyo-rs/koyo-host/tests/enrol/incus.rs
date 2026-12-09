//! Incus on the server (`docs/cloud.md` 3.1): the script installs it where the server has none,
//! as it installs git (`docs/hosts.md` H13), with the package manager the system has, as root or
//! through `sudo`, answering yes to it itself, with btrfs-progs, which it installs alone where Incus is there without it;
//! starts lxcfs, which the install leaves stopped; makes sure Incus answers the user `koyo` at its
//! socket, starting its socket where it isn't, and restarting its socket and daemon where they run
//! and nothing answers; and stops where it can't install it or start it, saying why.

use super::host::Host;
use super::stand_ins::{Incus, Koyo, State, User};
use super::{SHELLS, linux_said};

/// What the script says as it restarts Incus, which doesn't answer.
const RESTARTING: &str = "Restarting Incus, which doesn't answer on buildbox…\n";

#[test]
fn incus_is_installed_with_each_package_manager_the_script_knows_as_root_and_through_sudo() {
    for shell in SHELLS {
        let apt = "apt-get install -y incus-base btrfs-progs";
        let apt_quietly = format!("env DEBIAN_FRONTEND=noninteractive {apt}");
        let dnf = "dnf install -y incus btrfs-progs";
        let zypper = "zypper --non-interactive install incus btrfs-progs";
        let pacman = "pacman -S --noconfirm incus btrfs-progs";
        for (manager, calls) in [
            (
                "apt-get",
                &[("apt-get update", "apt-get update"), (apt_quietly.as_str(), apt)][..],
            ),
            ("dnf", &[(dnf, dnf)][..]),
            ("zypper", &[(zypper, zypper)][..]),
            ("pacman", &[(pacman, pacman)][..]),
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
                    calls.iter().map(|&(_, call)| call.to_owned()).collect()
                } else {
                    (calls.iter())
                        .flat_map(|(given, call)| [format!("sudo {given}"), (*call).to_owned()])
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
                    "sudo env DEBIAN_FRONTEND=noninteractive apt-get install -y btrfs-progs",
                    "apt-get install -y btrfs-progs",
                ][..],
            ),
            ("pacman", User::Root, &["pacman -S --noconfirm btrfs-progs"][..]),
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
fn a_server_whose_incus_the_script_cant_install_or_start_stops_with_its_sentence_before_fetching_koyo()
{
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
    let failing = State {
        incus: Incus::Failing,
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
            (
                failing,
                RESTARTING,
                "Job for incus.service failed because the control process exited with error code.\n\
                 Koyo couldn't start Incus on buildbox.",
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

#[test]
fn incus_that_doesnt_answer_koyo_is_started_or_restarted_and_a_rerun_changes_nothing() {
    let purged = State {
        incus: Incus::Purged,
        user: User::Root,
        koyo: Koyo::Ready,
        ..State::LINUX
    };
    let stopped = State {
        incus: Incus::Stopped,
        koyo: Koyo::Ready,
        ..State::LINUX
    };
    let restarted = "systemctl restart incus.socket incus.service";
    let started = "systemctl enable --now incus.socket";
    for shell in SHELLS {
        for (state, said, calls, switch, asks) in [
            (
                purged,
                format!("Installing Incus with apt-get…\n{RESTARTING}"),
                vec![restarted.to_owned()],
                "runuser -u koyo --",
                2,
            ),
            (
                stopped,
                String::new(),
                vec![format!("sudo {started}"), started.to_owned()],
                "sudo -u koyo",
                1,
            ),
        ] {
            let host = Host::new("incus-answers", shell, state);
            let ran = host.run(&host.facts());
            assert_eq!(
                (ran.code, ran.err.as_str()),
                (Some(0), ""),
                "{shell}: {ran:?}"
            );
            assert_eq!(ran.out, linux_said(&said, true), "{shell}");
            let incus: Vec<&str> = (ran.changes_by(&["systemctl"]).into_iter())
                .filter(|call| call.contains("incus"))
                .collect();
            assert_eq!(incus, calls, "{shell}");
            assert!(host.kept("unix.socket").is_some(), "{shell}: Incus answers");
            let as_koyo = format!("{switch} env -i HOME={} ", host.koyo_home().display());
            let asked: Vec<&String> = (ran.calls.iter())
                .filter(|call| call.ends_with(" incus info local:"))
                .collect();
            assert!(
                asked.len() == asks && asked.iter().all(|call| call.starts_with(&as_koyo)),
                "{shell}: asked as koyo: {asked:?}"
            );

            let again = host.run(&host.facts());
            assert_eq!(again.out, linux_said("", false), "{shell}: {again:?}");
            assert!(
                again.changes_by(&["systemctl"]).is_empty(),
                "{shell}: {again:?}"
            );
        }
    }
}
