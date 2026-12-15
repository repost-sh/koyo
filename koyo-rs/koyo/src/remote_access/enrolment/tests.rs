use koyo_gateway_control::{CodeId, JoinCode, Member};
use koyo_host::enrol::{self, Artifact, Facts, Linux, Mac};
use koyo_term_control::Program;
use koyo_workspace_control::Check;

use super::*;
use crate::remote_access::stand_in::{member, this_build};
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
        commit: koyo_host::COMMIT.to_owned(),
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
    member(3, "buildbox", true, this_build().unwrap())
}

/// An enrolment whose command started, carrying a code.
fn started() -> Stage {
    Stage::started("felipe@buildbox", CodeId::new().unwrap(), true)
}

/// Cloud on the server being prepared: the steps it took, `done`, and the one it's at, `step`.
fn preparing(done: &[Step], step: Option<Step>) -> Readiness {
    Readiness::Preparing {
        done: done.to_vec(),
        step,
    }
}

/// Cloud on the server not ready, as `reason` says, after the steps `done`, failed at `failed`.
fn not_ready(reason: Unready, done: &[Step], failed: Option<Step>) -> Readiness {
    Readiness::NotReady {
        reason,
        done: done.to_vec(),
        failed,
    }
}

/// A line of the sheet's checklist, marked as `mark` says.
fn marked(mark: Mark, words: &str) -> Line {
    Line::marked(mark, words)
}

/// A step of the line above it, marked as `mark` says.
fn step(mark: Mark, words: &str) -> Line {
    Line {
        step: true,
        ..Line::marked(mark, words)
    }
}

const RESTART: &str = "After a restart, buildbox stays offline until you log in to it over SSH.";

#[test]
fn an_enrolment_waits_for_the_host_then_says_cloud_there_and_whether_it_waits_for_a_login() {
    let code = CodeId::new().unwrap();
    let mut stage = Stage::started("felipe@buildbox", code, true);
    assert_eq!(stage.code(), Some(code));
    let waiting = [marked(Mark::Working, "Waiting for buildbox to join")];
    assert_eq!(stage.lines(None), waiting);
    stage.admitted(&member(2, "Felipe's iPhone", true, this_build().unwrap()), true);
    assert_eq!(stage.lines(None), waiting, "a phone isn't the host");
    stage.admitted(&buildbox(), true);
    let joined = marked(Mark::Done, "buildbox joined your devices");
    assert_eq!(stage.lines(None), std::slice::from_ref(&joined));
    assert_eq!((stage.host(), stage.code()), (Some(buildbox().device), None));
    let ready = Some(&Readiness::Ready);
    assert!(!stage.done(ready), "the host hasn't answered");

    stage.heard(true);
    assert_eq!(stage.lines(None), [joined, Line::said(RESTART)], "joined stays checked");
    assert!(stage.done(ready));
    let ready_first = [marked(Mark::Done, "buildbox is ready for Cloud."), Line::said(RESTART)];
    assert_eq!(stage.lines(ready), ready_first);
}

/// A server in the pool already, as one added again is, isn't said to join: only Cloud there.
#[test]
fn a_server_the_code_admitted_from_the_pool_is_said_only_by_cloud_there() {
    let mut stage = started();
    stage.admitted(&buildbox(), false);
    assert_eq!(stage.host(), Some(buildbox().device));
    assert!(stage.lines(None).is_empty());
    let preparing = preparing(&[], None);
    let says = [marked(Mark::Working, "Preparing buildbox for Cloud")];
    assert_eq!(stage.lines(Some(&preparing)), says);
}

/// Cloud on the server that joined, as the sheet's checklist says it: being prepared, each step
/// it took checked and the one it's at under way, a step it needn't take never said; ready, which
/// is done; or not ready, the preparation and the step it failed at marked failed and why under
/// them, with the rules that let its containers through a firewall, and Try Again where preparing
/// it again may make it ready.
#[test]
fn the_sheet_s_checklist_says_each_step_cloud_took_on_the_server_that_joined() {
    let mut stage = started();
    stage.admitted(&buildbox(), true);
    let joined = marked(Mark::Done, "buildbox joined your devices");
    let prepares = "Preparing buildbox for Cloud";
    let at_start = [joined.clone(), marked(Mark::Working, prepares)];
    assert_eq!(stage.lines(Some(&preparing(&[], None))), at_start);
    stage.heard(false);
    let storage = Step::Storage {
        size: 260_400_000_000,
        left: 20_000_000_000,
    };
    let making = "Making storage: 260 GB, leaving 20 GB to the system";
    let checking = "Checking that containers get a network";
    let building = "Building the base image";
    let at_network = preparing(&[storage], Some(Step::Network));
    let says = [
        joined.clone(),
        marked(Mark::Working, prepares),
        step(Mark::Done, making),
        step(Mark::Working, checking),
    ];
    assert_eq!(stage.lines(Some(&at_network)), says);
    let at_base = preparing(&[storage, Step::Network], Some(Step::Base));
    let says = [
        joined.clone(),
        marked(Mark::Working, prepares),
        step(Mark::Done, making),
        step(Mark::Done, checking),
        step(Mark::Working, building),
    ];
    assert_eq!(stage.lines(Some(&at_base)), says);
    let between = preparing(&[Step::Network], None);
    let says = [joined.clone(), marked(Mark::Working, prepares), step(Mark::Done, checking)];
    assert_eq!(stage.lines(Some(&between)), says, "storage it had isn't said");
    for at in [at_network, at_base, between] {
        assert!(!stage.done(Some(&at)) && rules(&at).is_none() && !tries_again(&at));
    }
    let ready = Readiness::Ready;
    assert_eq!(stage.lines(Some(&ready)), [marked(Mark::Done, "buildbox is ready for Cloud.")]);
    assert!(stage.done(Some(&ready)));

    let cut_off = Unready::NoNetwork {
        bridge: "koyobr0".to_owned(),
        failed: Check::Address,
    };
    let cut_off = not_ready(cut_off, &[storage], Some(Step::Network));
    let why = "Koyo's containers on buildbox get no network: something drops their requests to \
               buildbox on koyobr0, as a firewall does. Let them through, then choose Try Again.";
    let says = [
        joined.clone(),
        marked(Mark::Failed, prepares),
        step(Mark::Done, making),
        step(Mark::Failed, checking),
        Line::said(why),
    ];
    assert_eq!(stage.lines(Some(&cut_off)), says);
    assert_eq!(
        rules(&cut_off),
        Some([
            "iifname \"koyobr0\" udp dport { 53, 67, 547 } accept".to_owned(),
            "iifname \"koyobr0\" tcp dport 53 accept".to_owned(),
        ])
    );
    assert!(!stage.done(Some(&cut_off)) && tries_again(&cut_off));

    let no_incus = not_ready(Unready::NoIncus, &[], None);
    let why = "Incus doesn't answer on buildbox. Run Add Server over SSH again to set it up.";
    let says = [joined.clone(), marked(Mark::Failed, prepares), Line::said(why)];
    assert_eq!(stage.lines(Some(&no_incus)), says, "failed before any step");
    assert!(rules(&no_incus).is_none() && tries_again(&no_incus));
    let a_mac = not_ready(Unready::NotLinux, &[], None);
    assert!(!tries_again(&a_mac), "a Mac is never prepared");
    assert_eq!(stage.lines(None), [joined], "nothing of Cloud until it's heard");
}

/// The host that answered is prepared again where Cloud there, first heard since, isn't ready
/// and isn't being prepared; looked at once, so a later change is the person's to try again.
#[test]
fn the_host_that_answered_is_prepared_again_once_where_cloud_first_heard_isnt_ready() {
    let no_incus = not_ready(Unready::NoIncus, &[], None);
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
    assert!(!stage.prepares_again(Some(&preparing(&[], None))));
    assert!(!stage.prepares_again(Some(&no_incus)), "what it was first heard as decides");
}

#[test]
fn an_enrolment_whose_command_ended_says_nothing_of_waiting() {
    let mut stage = started();
    stage.ended();
    assert_eq!(stage.lines(None), Vec::<Line>::new());
    stage.admitted(&buildbox(), true);
    assert_eq!(stage.lines(None), [marked(Mark::Done, "buildbox joined your devices")]);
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
