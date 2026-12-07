use koyo_agent::protocol::methods::{ProviderState, ProviderStatus};
use koyo_gateway_control::{DeviceId, JoinCode};
use koyo_host::enrol::{self, Artifact, Facts, Linux, Mac};
use koyo_term_control::Program;

use super::*;
use crate::providers::KnownProvider;
use crate::test_support::said;

fn join() -> JoinCode {
    "KOYO:100.101.102.103:6278/48219937".parse().unwrap()
}

fn linux() -> Linux {
    let artifact = Artifact {
        sha256: "ab".repeat(32),
        bytes: 41_234_567,
        glibc: "2.36".to_owned(),
    };
    Linux {
        artifacts: "https://dl.koyo.codes/linux/v0.2.0".to_owned(),
        aarch64: artifact.clone(),
        x86_64: artifact,
    }
}

fn mac() -> Mac {
    Mac {
        feed: "https://dl.koyo.codes/aarch64-apple-darwin/feed.json".to_owned(),
        requirement: "identifier \"codes.koyo.desktop\" and anchor apple generic".to_owned(),
    }
}

/// What a release gives its hosts, with `linux` if it carries it.
fn for_hosts(linux: Option<Linux>) -> ForHosts {
    ForHosts {
        mac: Ok(mac()),
        linux,
    }
}

/// What a build made here gives its hosts, with `linux` if it carries it.
fn built_here(linux: Option<Linux>) -> ForHosts {
    ForHosts {
        mac: Err(Unreleased::NoFeed),
        linux,
    }
}

#[test]
fn the_command_is_the_enrolment_script_of_this_release_run_by_ssh_and_nothing_else() {
    let given = for_hosts(Some(linux()));
    let enrols = command("0.2.0", &given, join()).unwrap();
    let facts = Facts {
        version: "0.2.0".to_owned(),
        linux: given.linux,
        mac: Some(mac()),
        join: join(),
    };
    assert_eq!(
        enrols,
        enrol::command(&enrol::script(&facts).unwrap()),
        "Copy Command's string"
    );
    assert_eq!(
        over_ssh("felipe@buildbox", enrols.clone()),
        Program::Argv {
            program: "/usr/bin/ssh".to_owned(),
            args: vec![
                "-t".to_owned(),
                "--".to_owned(),
                "felipe@buildbox".to_owned(),
                enrols
            ],
        }
    );
    let macs = command("0.2.0", &for_hosts(None), join());
    assert!(macs.is_ok(), "a Mac needs only the feed and the requirement");
    let linux = command("0.2.0", &built_here(Some(linux())), join());
    assert!(linux.is_ok(), "a Linux host needs only the artifacts");
}

#[test]
fn a_build_adds_the_hosts_it_has_a_koyo_for() {
    assert_eq!(Adds::of(&for_hosts(Some(linux()))), Adds::Any);
    let macs = Adds::of(&for_hosts(None));
    assert_eq!(macs, Adds::Macs);
    assert!(macs.adds_any());
    assert!(macs.said().ends_with("so it can't add a Linux computer."));
    let linux = Adds::of(&built_here(Some(linux())));
    assert_eq!(linux, Adds::Linux(Unreleased::NoFeed));
    assert!(linux.adds_any());
    let none = Adds::of(&built_here(None));
    assert!(!none.adds_any());
    assert_eq!(
        none.said(),
        "This build can't add hosts: it was built here, not released."
    );
}

#[test]
fn a_destination_is_a_word_and_names_its_host() {
    assert_eq!(destination("  felipe@buildbox "), Some("felipe@buildbox"));
    assert_eq!(destination(""), None);
    assert_eq!(destination("felipe@build box"), None);
    assert_eq!(host_of("felipe@buildbox"), "buildbox");
    assert_eq!(host_of("koyo-studio"), "koyo-studio");
}

fn signed_out(provider: KnownProvider) -> ProviderStatus {
    ProviderStatus {
        state: ProviderState::SignedOut,
        sign_in_command: Some("claude /login".to_owned()),
        ..said(provider, None)
    }
}

#[test]
fn an_enrolment_waits_for_the_first_host_to_join_then_asks_its_agents() {
    let mut stage = Stage::started("felipe@buildbox", true);
    assert_eq!(stage.said(), ["Waiting for buildbox to join…"]);
    let phone = DeviceId::from_bytes([2; 32]);
    stage.joined(phone, "Felipe's iPhone", false);
    assert_eq!(stage.said(), ["Waiting for buildbox to join…"], "a phone isn't the host");
    let host = DeviceId::from_bytes([3; 32]);
    stage.joined(host, "buildbox", true);
    assert_eq!(stage.said(), ["buildbox joined your devices."]);

    stage.heard(&[signed_out(KnownProvider::Claude)], false);
    let claude = KnownProvider::Claude.display_name();
    assert_eq!(
        stage.said(),
        [format!("{claude} isn't signed in on buildbox.")]
    );
    let Stage::Agents { sign_ins, .. } = &stage else {
        panic!("{stage:?}");
    };
    assert_eq!(sign_ins[0].command, "claude /login");

    stage.heard(&[said(KnownProvider::Claude, None)], true);
    assert_eq!(
        stage.said(),
        [
            "buildbox is ready.",
            "After a restart, buildbox stays offline until you log in to it over SSH."
        ]
    );
}

#[test]
fn an_enrolment_whose_command_ended_says_nothing_of_waiting() {
    let mut stage = Stage::started("felipe@buildbox", true);
    stage.ended();
    assert_eq!(stage.said(), Vec::<String>::new());
    stage.joined(DeviceId::from_bytes([3; 32]), "buildbox", true);
    assert_eq!(stage.said(), ["buildbox joined your devices."]);
}

#[test]
fn an_enrolments_terminals_have_names_their_daemon_takes_whatever_the_host_or_agent_is_called() {
    for running in [Running::AddHost, Running::SignIn] {
        let request = terminal(running, Program::Shell, "/Users/ana".into());
        let Naming::After(name) = &request.name else {
            panic!("an enrolment's terminal is named after what it runs: {:?}", request.name);
        };
        assert!(koyo_term_control::terminal::is_terminal_name(name), "{name}");
        assert!(matches!(request.place, Place::NoWorktree { .. }));
    }
}
