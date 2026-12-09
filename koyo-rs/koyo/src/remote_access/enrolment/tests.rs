use koyo_gateway_control::{CodeId, JoinCode, Member};
use koyo_host::enrol::{self, Artifact, Facts, Linux, Mac};
use koyo_term_control::Program;
use koyo_workspace_control::Check;

use super::*;
use crate::remote_access::stand_in::member;
use crate::updates::Unreleased;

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
    let host = host_of("felipe@buildbox");
    let enrols = command("0.2.0", host, &given, join()).unwrap();
    let facts = Facts {
        host: "buildbox".to_owned(),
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
    let macs = command("0.2.0", host, &for_hosts(None), join());
    assert!(macs.is_ok(), "a Mac needs only the feed and the requirement");
    let linux = command("0.2.0", host, &built_here(Some(linux())), join());
    assert!(linux.is_ok(), "a Linux host needs only the artifacts");
}

#[test]
fn a_build_adds_a_linux_server_when_it_carries_koyo_for_linux_whatever_it_has_for_a_mac() {
    for carries in [for_hosts(Some(linux())), built_here(Some(linux()))] {
        let servers = Adds::of(&carries);
        assert_eq!(servers, Adds::Servers);
        assert!(servers.adds_any());
    }
    for carries_none in [for_hosts(None), built_here(None)] {
        let none = Adds::of(&carries_none);
        assert_eq!(none, Adds::None);
        assert!(!none.adds_any());
    }
}

#[test]
fn a_destination_is_a_word_and_names_its_host() {
    assert_eq!(destination("  felipe@buildbox "), Some("felipe@buildbox"));
    assert_eq!(destination(""), None);
    assert_eq!(destination("felipe@build box"), None);
    assert_eq!(host_of("felipe@buildbox"), "buildbox");
    assert_eq!(host_of("koyo-studio"), "koyo-studio");
}

/// The server buildbox, a member with an address.
fn buildbox() -> Member {
    member(3, "buildbox", true, None)
}

/// An enrolment whose command started, carrying a code.
fn started() -> Stage {
    Stage::started("felipe@buildbox", CodeId::new().unwrap(), true)
}

#[test]
fn an_enrolment_waits_for_the_host_then_says_cloud_there_and_whether_it_waits_for_a_login() {
    let code = CodeId::new().unwrap();
    let mut stage = Stage::started("felipe@buildbox", code, true);
    assert_eq!(stage.code(), Some(code));
    assert_eq!(stage.said(None), ["Waiting for buildbox to join…"]);
    stage.admitted(&member(2, "Felipe's iPhone", true, None), true);
    assert_eq!(stage.said(None), ["Waiting for buildbox to join…"], "a phone isn't the host");
    stage.admitted(&buildbox(), true);
    assert_eq!(stage.said(None), ["buildbox joined your devices."]);
    assert_eq!((stage.host(), stage.code()), (Some(buildbox().device), None));
    let ready = Some(&Readiness::Ready);
    assert!(!stage.done(ready), "the host hasn't answered");

    stage.heard(true);
    let restart = "After a restart, buildbox stays offline until you log in to it over SSH.";
    assert_eq!(stage.said(None), [restart]);
    assert!(stage.done(ready));
    assert_eq!(stage.said(ready), ["buildbox is ready for Cloud.", restart]);
}

/// Cloud on the server that joined, as the sheet says it: being prepared, at each step; ready,
/// which is done; or why not, with the rules that let its containers through a firewall, and Try
/// Again where preparing it again may make it ready.
/// A server in the pool already, as one added again is, isn't said to join: only Cloud there.
#[test]
fn a_server_the_code_admitted_from_the_pool_is_said_only_by_cloud_there() {
    let mut stage = started();
    stage.admitted(&buildbox(), false);
    assert_eq!(stage.host(), Some(buildbox().device));
    assert!(stage.said(None).is_empty());
    let preparing = Readiness::Preparing { step: None };
    assert_eq!(stage.said(Some(&preparing)), ["Preparing buildbox for Cloud…"]);
}

#[test]
fn the_sheet_says_how_cloud_stands_on_the_server_that_joined() {
    let mut stage = started();
    stage.admitted(&buildbox(), true);
    let preparing = |step| Readiness::Preparing { step };
    let prepares = "Preparing buildbox for Cloud…";
    assert_eq!(
        stage.said(Some(&preparing(None))),
        ["buildbox joined your devices.", prepares]
    );
    stage.heard(false);
    let storage = Step::Storage {
        size: 260_400_000_000,
        left: 20_000_000_000,
    };
    for (step, says) in [
        (storage, "Making storage: 260 GB, leaving 20 GB to the system."),
        (Step::Network, "Checking that containers get a network…"),
        (Step::Base, "Building the base image…"),
    ] {
        let at = preparing(Some(step));
        assert_eq!(stage.said(Some(&at)), [prepares, says]);
        assert!(!stage.done(Some(&at)) && rules(&at).is_none() && !tries_again(&at));
    }
    let ready = Readiness::Ready;
    assert_eq!(stage.said(Some(&ready)), ["buildbox is ready for Cloud."]);
    assert!(stage.done(Some(&ready)));

    let cut_off = Readiness::NotReady {
        reason: Unready::NoNetwork {
            bridge: "koyobr0".to_owned(),
            failed: Check::Address,
        },
    };
    assert_eq!(
        stage.said(Some(&cut_off)),
        [
            "Koyo's containers on buildbox get no network: something drops their requests to \
             buildbox on koyobr0, as a firewall does. Let them through, then choose Try Again."
        ]
    );
    assert_eq!(
        rules(&cut_off),
        Some([
            "iifname \"koyobr0\" udp dport { 53, 67, 547 } accept".to_owned(),
            "iifname \"koyobr0\" tcp dport 53 accept".to_owned(),
        ])
    );
    assert!(!stage.done(Some(&cut_off)) && tries_again(&cut_off));

    let no_incus = Readiness::NotReady {
        reason: Unready::NoIncus,
    };
    assert_eq!(
        stage.said(Some(&no_incus)),
        ["Incus doesn't answer on buildbox. Run Add Server over SSH again to set it up."]
    );
    assert!(rules(&no_incus).is_none() && tries_again(&no_incus));
    let a_mac = Readiness::NotReady {
        reason: Unready::NotLinux,
    };
    assert!(!tries_again(&a_mac), "a Mac is never prepared");
    assert!(stage.said(None).is_empty(), "nothing of Cloud until it's heard");
}

/// The host that answered is prepared again where Cloud there, first heard since, isn't ready
/// and isn't being prepared; looked at once, so a later change is the person's to try again.
#[test]
fn the_host_that_answered_is_prepared_again_once_where_cloud_first_heard_isnt_ready() {
    let no_incus = Readiness::NotReady {
        reason: Unready::NoIncus,
    };
    let answered = || {
        let mut stage = started();
        stage.admitted(&buildbox(), true);
        assert!(!stage.prepares_again(Some(&no_incus)), "not before it answered");
        stage.heard(false);
        stage
    };
    let mut stage = answered();
    assert!(!stage.prepares_again(None), "Cloud there not heard yet");
    assert!(stage.prepares_again(Some(&no_incus)));
    assert!(!stage.prepares_again(Some(&no_incus)), "once");
    let mut stage = answered();
    assert!(!stage.prepares_again(Some(&Readiness::Preparing { step: None })));
    assert!(!stage.prepares_again(Some(&no_incus)), "what it was first heard as decides");
}

#[test]
fn an_enrolment_whose_command_ended_says_nothing_of_waiting() {
    let mut stage = started();
    stage.ended();
    assert_eq!(stage.said(None), Vec::<String>::new());
    stage.admitted(&buildbox(), true);
    assert_eq!(stage.said(None), ["buildbox joined your devices."]);
}

#[test]
fn an_enrolments_terminal_has_a_name_its_daemon_takes_whatever_the_host_is_called() {
    let request = terminal(Program::Shell, "/Users/ana".into());
    let Naming::After(name) = &request.name else {
        panic!("an enrolment's terminal is named after what it runs: {:?}", request.name);
    };
    assert!(koyo_term_control::terminal::is_terminal_name(name), "{name}");
    assert!(matches!(request.place, Place::NoWorktree { .. }));
}
