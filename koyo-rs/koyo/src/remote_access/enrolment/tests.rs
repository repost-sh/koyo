use koyo_daemon::harnesses::record::Installed;
use koyo_gateway_control::{DeviceId, JoinCode};
use koyo_host::enrol::{self, Artifact, Facts, Linux, Mac};
use koyo_term_control::Program;
use koyo_workspace_control::Check;

use super::*;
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

const MAC: DeviceId = DeviceId::from_bytes([1; 32]);
const BUILDBOX: DeviceId = DeviceId::from_bytes([3; 32]);

/// What a device records of a harness it has at `version`, bringing it to `bringing`.
fn had(version: Option<&str>, bringing: Option<Bringing>) -> Had {
    Had {
        installed: version.map(|version| Installed {
            version: Some(version.to_owned()),
        }),
        bringing,
    }
}

/// The pool's records of the harnesses, `(device, harness, had)` each.
fn records(records: Vec<(DeviceId, Harness, Had)>) -> BTreeMap<String, Had> {
    (records.into_iter())
        .map(|(device, harness, had)| (record::name(&device, harness), had))
        .collect()
}

fn agent(harness: Harness, version: &str, stands: Stands) -> Agent {
    Agent {
        harness,
        version: version.to_owned(),
        stands,
    }
}

#[test]
fn each_harness_this_mac_has_stands_on_the_host_as_its_record_of_koyos_copy_says() {
    let failed = Bringing::Failed {
        to: "1.4.0".to_owned(),
        error: "it ended with exit status: 1".to_owned(),
    };
    let pool = records(vec![
        (MAC, Harness::Claude, had(Some("2.1.3"), None)),
        (BUILDBOX, Harness::Claude, had(Some("2.1.0"), None)),
        (MAC, Harness::Antigravity, had(Some("1.2.0"), None)),
        (MAC, Harness::Gemini, had(Some("0.20.0"), None)),
        (MAC, Harness::Opencode, had(Some("1.4.0"), None)),
        (BUILDBOX, Harness::Opencode, had(Some("1.3.9"), Some(failed))),
    ]);
    assert_eq!(
        agents(&pool, MAC, BUILDBOX),
        [
            agent(Harness::Claude, "2.1.3", Stands::Checking),
            agent(Harness::Antigravity, "1.2.0", Stands::NotOnHosts(NotOnHosts::NoVersion)),
            agent(Harness::Gemini, "0.20.0", Stands::NotOnHosts(NotOnHosts::UpdatesItself)),
            agent(
                Harness::Opencode,
                "1.4.0",
                Stands::Failed("it ended with exit status: 1".to_owned())
            ),
        ]
    );

    let installing = Bringing::Installing { to: "2.1.3".to_owned() };
    let earlier = Bringing::Installing { to: "1.4.0".to_owned() };
    let pool = records(vec![
        (MAC, Harness::Claude, had(Some("2.1.3"), None)),
        (BUILDBOX, Harness::Claude, had(None, Some(installing))),
        (MAC, Harness::Opencode, had(Some("1.4.1"), None)),
        (BUILDBOX, Harness::Opencode, had(Some("1.3.9"), Some(earlier))),
        (BUILDBOX, Harness::Gemini, had(Some("0.21.0"), None)),
    ]);
    assert_eq!(
        agents(&pool, MAC, BUILDBOX),
        [
            agent(Harness::Claude, "2.1.3", Stands::Installing),
            agent(Harness::Opencode, "1.4.1", Stands::Checking),
        ],
        "a copy brought to a version this Mac had before is yet to be said; a harness of the \
         host's own and not this Mac's isn't shown"
    );
    let pool = records(vec![
        (MAC, Harness::Claude, had(Some("2.1.3"), None)),
        (BUILDBOX, Harness::Claude, had(Some("2.1.3"), None)),
    ]);
    assert_eq!(
        agents(&pool, MAC, BUILDBOX),
        [agent(Harness::Claude, "2.1.3", Stands::Installed)]
    );
}

#[test]
fn an_enrolment_waits_for_the_host_then_shows_this_macs_harnesses_there_until_none_is_under_way() {
    let mut stage = Stage::started("felipe@buildbox", true);
    assert_eq!(stage.said(None), ["Waiting for buildbox to join…"]);
    let phone = DeviceId::from_bytes([2; 32]);
    stage.joined(phone, "Felipe's iPhone", false);
    assert_eq!(stage.said(None), ["Waiting for buildbox to join…"], "a phone isn't the host");
    stage.joined(BUILDBOX, "buildbox", true);
    assert_eq!(stage.said(None), ["buildbox joined your devices."]);
    assert_eq!(stage.host(), Some(BUILDBOX));

    let checking = vec![
        agent(Harness::Claude, "2.1.3", Stands::Checking),
        agent(Harness::Opencode, "1.4.1", Stands::Needs("tar".to_owned())),
    ];
    stage.agents(checking.clone());
    assert_eq!(stage.said(None), ["buildbox joined your devices."], "the host hasn't answered");
    stage.heard(true, checking);
    let restart = "After a restart, buildbox stays offline until you log in to it over SSH.";
    let needs = "OpenCode isn't installed on buildbox: its installer needs tar, which buildbox \
                 doesn't have.";
    assert_eq!(
        stage.said(None),
        ["Checking Claude Code on buildbox…", needs, restart]
    );

    stage.agents(vec![
        agent(Harness::Claude, "2.1.3", Stands::Installing),
        agent(Harness::Opencode, "1.4.1", Stands::Needs("tar".to_owned())),
    ]);
    assert_eq!(
        stage.said(None),
        ["Installing Claude Code 2.1.3 on buildbox…", needs, restart]
    );

    stage.agents(vec![
        agent(Harness::Claude, "2.1.3", Stands::Failed("it ended with exit status: 1".to_owned())),
        agent(Harness::Antigravity, "1.2.0", Stands::NotOnHosts(NotOnHosts::NoVersion)),
        agent(Harness::Gemini, "0.20.0", Stands::NotOnHosts(NotOnHosts::UpdatesItself)),
    ]);
    let ready = Some(&Readiness::Ready);
    assert!(stage.done(ready));
    assert_eq!(
        stage.said(ready),
        [
            "buildbox is ready for Cloud.",
            "Claude Code 2.1.3 didn't install on buildbox: it ended with exit status: 1. Koyo \
             tries again.",
            "Google Antigravity isn't installed on buildbox: its installer can't install 1.2.0, \
             only the latest.",
            "Gemini CLI isn't installed on buildbox: Koyo can't keep it from updating itself.",
            restart,
        ]
    );
    stage.agents(vec![agent(Harness::Claude, "2.1.3", Stands::Installed)]);
    assert_eq!(stage.said(ready), ["buildbox is ready for Cloud.", restart], "it stays ready");
}

#[test]
fn a_host_where_every_harness_is_installed_is_ready_as_it_answers() {
    let mut stage = Stage::started("felipe@buildbox", true);
    stage.joined(BUILDBOX, "buildbox", true);
    stage.heard(false, vec![agent(Harness::Claude, "2.1.3", Stands::Installed)]);
    assert_eq!(stage.said(Some(&Readiness::Ready)), ["buildbox is ready for Cloud."]);
}

/// Cloud on the server that joined, as the sheet says it: being prepared, at each step, while
/// its harnesses are brought to it; ready, done once none is under way; or why not, with the
/// rules that let its containers through a firewall, and Try Again where preparing it again
/// may make it ready.
#[test]
fn the_sheet_says_how_cloud_stands_on_the_server_that_joined() {
    let mut stage = Stage::started("felipe@buildbox", true);
    stage.joined(BUILDBOX, "buildbox", true);
    let preparing = |step| Readiness::Preparing { step };
    let prepares = "Preparing buildbox for Cloud…";
    assert_eq!(
        stage.said(Some(&preparing(None))),
        ["buildbox joined your devices.", prepares]
    );
    stage.heard(false, vec![agent(Harness::Claude, "2.1.3", Stands::Installing)]);
    let installing = "Installing Claude Code 2.1.3 on buildbox…";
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
        assert_eq!(stage.said(Some(&at)), [installing, prepares, says]);
        assert!(!stage.done(Some(&at)) && rules(&at).is_none() && !tries_again(&at));
    }
    let ready = Readiness::Ready;
    assert_eq!(stage.said(Some(&ready)), [installing, "buildbox is ready for Cloud."]);
    assert!(!stage.done(Some(&ready)), "a harness is under way");

    stage.agents(vec![agent(Harness::Claude, "2.1.3", Stands::Installed)]);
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
        [
            "Koyo needs Incus on buildbox, and Incus isn't installed or isn't running there. \
             Install or start it, then choose Try Again."
        ]
    );
    assert!(rules(&no_incus).is_none() && tries_again(&no_incus));
    let a_mac = Readiness::NotReady {
        reason: Unready::NotLinux,
    };
    assert!(!tries_again(&a_mac), "a Mac is never prepared");
    assert!(stage.said(None).is_empty(), "nothing of Cloud until it's heard");
}

#[test]
fn an_enrolment_whose_command_ended_says_nothing_of_waiting() {
    let mut stage = Stage::started("felipe@buildbox", true);
    stage.ended();
    assert_eq!(stage.said(None), Vec::<String>::new());
    stage.joined(DeviceId::from_bytes([3; 32]), "buildbox", true);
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
