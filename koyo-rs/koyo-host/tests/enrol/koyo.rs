//! The user `koyo` (`docs/cloud.md` C10, 3.1): made once, as a system user with its home and
//! bash, and left alone when it's there; put in `incus-admin`, its service manager given a kill
//! order of -900 by a drop-in of the system's and kept running with nobody logged in, each as
//! root or else through `sudo`; its manager restarted when it ran before those changed; and
//! Koyo installed, switched on and joined as it.

use super::host::Host;
use super::stand_ins::{Incus, Koyo, State, UID, User};
use super::{MAKING, SHELLS, hands_over, join, linux_said};

/// How `useradd` is asked to make the user `koyo`.
const USERADD: &str =
    "useradd --system --user-group --home-dir /var/lib/koyo --create-home --shell /bin/bash koyo";

#[test]
fn the_user_koyo_is_made_once_and_left_alone_when_it_is_there() {
    let made = State {
        koyo: Koyo::Made,
        ..State::LINUX
    };
    for shell in SHELLS {
        let host = Host::new("koyo-made", shell, State::LINUX);
        let ran = host.run(&host.facts());
        assert_eq!(ran.code, Some(0), "{shell}: {ran:?}");
        assert_eq!(ran.out, linux_said(MAKING, true), "{shell}");
        assert_eq!(
            ran.as_root("useradd"),
            [format!("sudo {USERADD}"), USERADD.to_owned()],
            "{shell}"
        );
        let again = host.run(&host.facts());
        assert_eq!(again.out, linux_said("", false), "{shell}: {again:?}");
        assert!(again.of(&["useradd"]).is_empty(), "{shell}");

        let host = Host::new("koyo-there", shell, made);
        let ran = host.run(&host.facts());
        assert_eq!(ran.code, Some(0), "{shell}: {ran:?}");
        assert_eq!(ran.out, linux_said("", true), "{shell}");
        assert!(ran.of(&["useradd"]).is_empty(), "{shell}: {ran:?}");
        assert_eq!(
            host.kept("groups").as_deref(),
            Some("koyo incus-admin"),
            "{shell}: readied all the same"
        );
    }
}

#[test]
fn koyo_joins_incus_admin_gets_its_drop_in_and_lingers_as_root_or_through_sudo() {
    let as_root = State {
        user: User::Root,
        koyo: Koyo::Made,
        ..State::LINUX
    };
    let through_sudo = State {
        koyo: Koyo::Running,
        ..State::LINUX
    };
    let drop_in = format!(
        "install -D -m 644 /dev/stdin /etc/systemd/system/user@{UID}.service.d/koyo.conf"
    );
    for shell in SHELLS {
        for (state, sudo, manager) in [
            (as_root, "", "start"),
            (through_sudo, "sudo ", "restart"),
        ] {
            let host = Host::new("koyo-ready", shell, state);
            let ran = host.run(&host.facts());
            assert_eq!(
                (ran.code, ran.err.as_str()),
                (Some(0), ""),
                "{shell}: {ran:?}"
            );
            let readied = [
                "systemctl enable --now lxcfs.service".to_owned(),
                "usermod -aG incus-admin koyo".to_owned(),
                drop_in.clone(),
                "systemctl daemon-reload".to_owned(),
                "loginctl enable-linger koyo".to_owned(),
                format!("systemctl {manager} user@{UID}.service"),
            ];
            let changes = ran.changes();
            let as_root: Vec<&str> = (changes.iter().copied())
                .filter(|call| !call.starts_with("sudo "))
                .take(readied.len())
                .collect();
            assert_eq!(as_root, readied, "{shell}: {changes:?}");
            let sudo_asked: Vec<String> = (changes.iter())
                .filter_map(|call| call.strip_prefix("sudo "))
                .filter(|call| !call.starts_with("-u koyo "))
                .map(|call| format!("sudo {call}"))
                .collect();
            let switch = if sudo.is_empty() {
                assert!(sudo_asked.is_empty(), "{shell}: {sudo_asked:?}");
                "runuser -u koyo --"
            } else {
                let through: Vec<String> = (readied.iter())
                    .map(|call| format!("sudo {call}"))
                    .collect();
                assert_eq!(sudo_asked, through, "{shell}");
                "sudo -u koyo"
            };
            assert!(
                changes.iter().any(|call| hands_over(&host, call, switch)),
                "{shell}: {changes:?}"
            );
            assert_eq!(
                host.kept("drop-in").as_deref(),
                Some("[Service]\nOOMScoreAdjust=-900\n"),
                "{shell}"
            );
            assert_eq!(host.kept("groups").as_deref(), Some("koyo incus-admin"));
            assert!(host.kept("linger").is_some() && host.kept("manager").is_some());
            assert_eq!(
                ran.of(&["koyo"]),
                ["koyo install", "koyo remote on", join().as_str()],
                "{shell}"
            );
            assert!(
                host.koyo_home().join(".koyo-remote-on").exists(),
                "{shell}: switched on in koyo's home"
            );
        }
    }
}

#[test]
fn signed_in_as_koyo_its_own_koyo_isnt_an_earlier_add_hosts_and_it_installs_as_itself() {
    let koyo = State {
        incus: Incus::Running,
        user: User::Koyo,
        koyo: Koyo::Ready,
        ..State::LINUX
    };
    for shell in SHELLS {
        let host = Host::new("koyo-itself", shell, koyo).with_earlier_koyo();
        let ran = host.run(&host.facts());
        assert_eq!(
            (ran.code, ran.err.as_str()),
            (Some(0), ""),
            "{shell}: {ran:?}"
        );
        assert_eq!(ran.out, linux_said("", true), "{shell}");
        assert_eq!(
            ran.changes()
                .into_iter()
                .filter(|call| !call.starts_with("curl "))
                .collect::<Vec<_>>(),
            ["koyo install", "koyo remote on", join().as_str()],
            "{shell}: no sudo, no switch of user"
        );
        assert!(
            host.koyo_home()
                .join(".local/share/koyo/current/koyo")
                .is_file(),
            "{shell}: installed in koyo's home"
        );
    }
}
