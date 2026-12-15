use std::process::Command;

use super::*;

/// A Developer ID build's requirement, as long as one gets.
const REQUIREMENT: &str = "identifier \"codes.koyo.desktop\" and anchor apple generic and \
                           certificate 1[field.1.2.840.113635.100.6.2.6] /* exists */ and \
                           certificate leaf[field.1.2.840.113635.100.6.1.13] /* exists */ and \
                           certificate leaf[subject.OU] = ABCDE12345";

/// A change to the facts.
type Change = fn(&mut Facts);

fn facts() -> Facts {
    Facts {
        host: "buildbox".to_owned(),
        version: "0.3.0".to_owned(),
        commit: "3a1f2b3c".repeat(5),
        linux: Some(Linux {
            artifacts: "https://github.com/koyo/koyo/releases/download/v0.3.0".to_owned(),
            aarch64: Artifact {
                sha256: "a".repeat(64),
                bytes: 52_428_800,
                glibc: "2.36".to_owned(),
            },
            x86_64: Artifact {
                sha256: "0123456789abcdef".repeat(4),
                bytes: 53_000_123,
                glibc: "2.36".to_owned(),
            },
        }),
        mac: Some(Mac {
            feed: "https://releases.koyo.codes/aarch64-apple-darwin/feed.json".to_owned(),
            requirement: REQUIREMENT.to_owned(),
        }),
        join: "[fd7a:115c:a1e0::7b01:6f2c]:7000 · 4821 9937"
            .parse()
            .unwrap(),
    }
}

/// The Linux artifacts of `facts`, which has them.
fn linux(facts: &mut Facts) -> &mut Linux {
    facts.linux.as_mut().unwrap()
}

/// The Mac release of `facts`, which has it.
fn mac(facts: &mut Facts) -> &mut Mac {
    facts.mac.as_mut().unwrap()
}

#[test]
fn the_script_is_told_only_what_the_hosts_this_koyo_adds_need() {
    let joins = "address='[fd7a:115c:a1e0::7b01:6f2c]:7000'\ncode='4821 9937'\n";
    let mut macs = facts();
    macs.linux = None;
    let header = format!(
        "host='buildbox'\nversion='0.3.0'\ncommit='{commit}'\n\
         feed='https://releases.koyo.codes/aarch64-apple-darwin/feed.json'\n\
         requirement='{REQUIREMENT}'\n\
         {joins}",
        commit = "3a1f2b3c".repeat(5)
    );
    assert_eq!(script(&macs).unwrap(), header + TEMPLATE);

    let mut linux = facts();
    linux.mac = None;
    let sha256 = "0123456789abcdef".repeat(4);
    let header = format!(
        "host='buildbox'\nversion='0.3.0'\ncommit='{commit}'\n\
         artifacts='https://github.com/koyo/koyo/releases/download/v0.3.0'\n\
         aarch64_sha256='{}'\naarch64_bytes='52428800'\naarch64_glibc='2.36'\n\
         x86_64_sha256='{sha256}'\nx86_64_bytes='53000123'\nx86_64_glibc='2.36'\n\
         {joins}",
        "a".repeat(64),
        commit = "3a1f2b3c".repeat(5)
    );
    assert_eq!(script(&linux).unwrap(), header + TEMPLATE);
}

#[test]
fn a_fact_that_holds_what_its_kind_never_does_is_refused() {
    let unfit: [(&str, Change, &str); 10] = [
        ("host", |facts| facts.host.push_str("'; rm -rf ~; '"), ""),
        ("host", |facts| facts.host = String::new(), ""),
        (
            "requirement",
            |facts| mac(facts).requirement.push_str("' ; rm -rf ~ '"),
            "",
        ),
        (
            "requirement",
            |facts| mac(facts).requirement = "a\\b".to_owned(),
            "a\\b",
        ),
        (
            "artifacts",
            |facts| linux(facts).artifacts = "http://koyo.test".to_owned(),
            "http://koyo.test",
        ),
        (
            "feed",
            |facts| mac(facts).feed = "https://koyo.test/$(id)".to_owned(),
            "https://koyo.test/$(id)",
        ),
        (
            "version",
            |facts| facts.version = "0.3.0-rc1".to_owned(),
            "0.3.0-rc1",
        ),
        ("version", |facts| facts.version = "../0".to_owned(), "../0"),
        (
            "x86_64_sha256",
            |facts| linux(facts).x86_64.sha256 = "A".repeat(64),
            "",
        ),
        (
            "aarch64_glibc",
            |facts| linux(facts).aarch64.glibc = "2.36 ".to_owned(),
            "2.36 ",
        ),
    ];
    for (fact, change, value) in unfit {
        let mut facts = facts();
        change(&mut facts);
        let refused = script(&facts).unwrap_err();
        assert_eq!(refused.fact, fact, "{refused:?}");
        if !value.is_empty() {
            assert_eq!(refused.value, value);
        }
    }
}

#[test]
fn the_command_is_fixed_but_for_the_script_in_base64_and_stays_under_32_kib() {
    let script = script(&facts()).unwrap();
    let command = command(&script);
    let encoded = command
        .strip_prefix("sh -c 'eval \"$(printf %s \"$0\" | base64 -d)\"' ")
        .unwrap();
    assert_eq!(STANDARD.decode(encoded).unwrap(), script.as_bytes());
    assert!(command.len() < 32 * 1024, "{} bytes", command.len());
}

#[test]
fn every_login_shell_runs_the_command_as_sh_runs_the_script() {
    let script = "said='it'\\''s run'\nprintf '%s:%s\\n' \"$said\" \"$#\"\n";
    let shells: &[&str] = if cfg!(target_os = "macos") {
        &[
            "/bin/sh",
            "/bin/bash",
            "/bin/dash",
            "/bin/zsh",
            "/bin/ksh",
            "/bin/tcsh",
        ]
    } else {
        &["/bin/sh", "/bin/bash", "/bin/dash", "/bin/zsh"]
    };
    for shell in shells {
        let ran = Command::new(shell)
            .arg("-c")
            .arg(command(script))
            .output()
            .unwrap();
        assert!(
            ran.status.success(),
            "{shell}: {}",
            String::from_utf8_lossy(&ran.stderr)
        );
        assert_eq!(
            String::from_utf8_lossy(&ran.stdout),
            "it's run:0\n",
            "{shell}"
        );
    }
}
