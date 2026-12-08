//! What a device records of its harnesses (`docs/hosts.md` 5.2): a host switched on and joined
//! from its command line, as Add Host's command does, never records a harness's version or a
//! file of the person's on it, nor runs their harness, so its main machine holds nothing of
//! them; a code its command line shows makes a device nothing; and a code Koyo's window shows
//! makes it a main machine, which records its harnesses from then on.

use std::os::unix::fs::PermissionsExt as _;
use std::path::Path;
use std::time::Instant;

use koyo_gateway_control::harness_role::{self, HarnessRole};
use koyo_gateway_control::kinds::{FILE, HARNESS};
use koyo_gateway_control::{Code, Kind, Record, Sha256};
use koyo_host::blocking::Blocking;
use koyo_host::remote::CODE_LIFETIME;

use super::{Host, WAIT};

/// The person's own files in a home, as Claude Code's global folder there holds them.
const PERSONS: [(&str, &str); 2] = [
    (".claude/CLAUDE.md", "the person's own\n"),
    (".claude/skills/theirs/SKILL.md", "the person's skill\n"),
];

#[test]
fn a_host_switched_on_and_joined_from_its_command_line_never_records_the_persons_harnesses() {
    let (alpha, beta) = (Host::new("alpha"), Host::new("beta"));
    put(&alpha.home().join(".claude/CLAUDE.md"), "alpha's\n");
    persons(&beta);
    alpha.said(&["on"]);
    beta.said(&["on"]);
    until("beta's gateway read its login", || {
        beta.daemons.gateway_dir().start_environment().exists()
    });

    let code = shown_in_window(&alpha).to_string();
    let (address, secret) = code.split_once(" · ").unwrap();
    beta.said(&["join", address, secret]);
    let copy = beta.root.join("d/harnesses/.claude/CLAUDE.md");
    until("beta's copy has alpha's file", || {
        std::fs::read_to_string(&copy).is_ok_and(|text| text == "alpha's\n")
    });

    let main = alpha.device();
    let follows = HarnessRole::Follows { main };
    assert_eq!(harness_role::read(&beta.daemons.gateway_dir()).unwrap(), follows);
    for host in [&alpha, &beta] {
        for kind in [FILE, HARNESS] {
            assert_eq!(own(host, &beta, &kind), Vec::<Record>::new(), "{kind:?}");
        }
    }
    for (_, text) in PERSONS {
        let held = alpha.gateway().contents(Sha256::of(text.as_bytes()), &mut Vec::new());
        assert!(held.is_err(), "alpha holds the contents {text:?}");
    }
    assert!(!beta.home().join("persons.log").exists(), "the person's Claude Code ran");
}

#[test]
fn a_code_the_window_shows_starts_recording_and_one_the_command_line_shows_doesnt() {
    let alpha = Host::new("alpha");
    persons(&alpha);
    alpha.said(&["on"]);
    until("alpha's gateway read its login", || {
        alpha.daemons.gateway_dir().start_environment().exists()
    });

    alpha.code();
    let role = || harness_role::read(&alpha.daemons.gateway_dir()).unwrap();
    assert_eq!(role(), HarnessRole::Neither);
    assert_eq!(own(&alpha, &alpha, &FILE), Vec::<Record>::new());

    shown_in_window(&alpha);
    assert_eq!(role(), HarnessRole::Records);
    until("alpha records its files and its Claude Code", || {
        let files = own(&alpha, &alpha, &FILE);
        let contents = |text: &str| Some(Sha256::of(text.as_bytes()));
        (PERSONS.iter()).all(|(_, text)| {
            (files.iter()).any(|record| record.value().contents() == contents(text))
        }) && own(&alpha, &alpha, &HARNESS).len() == 1
    });
}

/// A code Koyo's window on `host` shows, as Add Host's enrolment and Settings make one.
fn shown_in_window(host: &Host) -> Code {
    let code = host.access().mint_code(CODE_LIFETIME, true, Blocking::lent());
    code.unwrap()
}

/// Puts the person's own files in `host`'s home, and a Claude Code of theirs on its login
/// `PATH`, which says it ran.
fn persons(host: &Host) {
    let home = host.home();
    for (path, text) in PERSONS {
        put(&home.join(path), text);
    }
    let ran = home.join("persons.log");
    let claude = home.join("bin/claude");
    let script = format!("#!/bin/sh\necho ran >> '{}'\necho '2.0.0 (Claude Code)'\n", ran.display());
    put(&claude, &script);
    std::fs::set_permissions(&claude, std::fs::Permissions::from_mode(0o755)).unwrap();
}

fn put(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

/// The records of `kind` that `of` wrote, as `host`'s gateway holds them, removed ones too.
fn own(host: &Host, of: &Host, kind: &Kind) -> Vec<Record> {
    let device = format!("{}/", of.device());
    let records = host.gateway().records(kind.clone()).unwrap();
    (records.into_iter())
        .filter(|record| record.key().name.as_str().starts_with(&device))
        .collect()
}

/// Waits until `holds`.
fn until(what: &str, holds: impl Fn() -> bool) {
    let until = Instant::now() + WAIT;
    while !holds() {
        assert!(Instant::now() < until, "never {what}");
        std::thread::park_timeout(std::time::Duration::from_millis(50));
    }
}
