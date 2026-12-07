use super::support::with_debt;
use crate::imports::support::{KOYO_HOST, KOYO_HOST_DEBT};
use crate::support::Scratch;

/// A checkout whose koyo-host root declares `a`, `blocking` and `logs` and launches, whose
/// `blocking.rs` makes a `Blocking` as only it may, whose log sink blocks as it pleases, and
/// whose `a.rs` blocks once lent a `Blocking`, once not, launches where it may not and makes a
/// `Blocking` of its own.
fn koyo_host(name: &str, list: &str) -> Scratch {
    let scratch = with_debt(name, &[("main.rs", "")], "");
    let files = [
        (
            "lib.rs",
            "\
pub mod a;
pub mod blocking;
pub mod logs;
pub fn main() {
    blocking::at_launch(\"x\", |may| a::run(may));
}
",
        ),
        (
            "a.rs",
            "\
use crate::blocking::{self, Blocking};
pub fn run(_: Blocking<'_>) {
    std::fs::read(\"lent\");
}
pub fn later() {
    blocking::thread(\"x\", |_| std::fs::read(\"lent\"));
    std::fs::read(\"owed\");
    blocking::at_launch(\"x\", |_| ());
    let _ = Blocking::lent();
}
",
        ),
        (
            "blocking.rs",
            "pub fn thread() {\n    let _ = Blocking::lent();\n}\n",
        ),
        ("logs/mod.rs", "mod sink;\n"),
        (
            "logs/sink.rs",
            "fn open() {\n    std::fs::File::create(\"x\");\n}\n",
        ),
    ];
    for (path, text) in files {
        scratch.write(&format!("{KOYO_HOST}{path}"), text);
    }
    scratch.write(KOYO_HOST_DEBT, list);
    scratch
}

/// koyo-host's shipped build is walked from its root as the app's is, its calls held to a list
/// of its own, its log sink free, `at_launch` its root's alone and `Blocking::lent` its
/// `blocking.rs`'s.
#[test]
fn koyo_hosts_calls_are_held_to_its_own_list() {
    let unlisted = koyo_host("koyo-host-unlisted", "").run(&[]);
    assert_eq!(unlisted.code, 1);
    assert_eq!(
        unlisted.findings(),
        [
            "koyo-rs/koyo-host/src/a.rs:7:5: blocking call: std::fs::read",
            "koyo-rs/koyo-host/src/a.rs:8:5: launch read: crate::blocking::at_launch",
            "koyo-rs/koyo-host/src/a.rs:9:13: forged blocking: crate::blocking::Blocking::lent",
        ]
    );
    let listed = koyo_host("koyo-host-listed", "koyo-host/src/a.rs 1\n").run(&[]);
    assert_eq!(
        listed.findings(),
        [
            "koyo-rs/koyo-host/src/a.rs:8:5: launch read: crate::blocking::at_launch",
            "koyo-rs/koyo-host/src/a.rs:9:13: forged blocking: crate::blocking::Blocking::lent",
        ]
    );
}
