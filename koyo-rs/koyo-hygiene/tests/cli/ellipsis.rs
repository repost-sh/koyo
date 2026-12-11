use crate::imports::support::checkout;
use crate::support::Run;

/// The ellipses the run reports, as `<file>:<line>:<column>: ellipsis: <the line that holds it>`.
fn ellipses(run: &Run) -> Vec<&str> {
    run.findings()
        .into_iter()
        .filter(|line| line.contains(": ellipsis: "))
        .collect()
}

/// The line of `a.rs` with its four ellipses.
const SAID: &str = "[\"Settings\u{2026}\", \"Loading.... Done\", \"Wait\\u{2026}\", r#\"raw...\"#]";

/// Every string of each crate's build is held to it, however the ellipsis is written, and the
/// strings of its tests, its doc comments, its log lines and what it hands another program
/// are not.
#[test]
fn a_string_a_crate_builds_has_no_ellipsis() {
    let scratch = checkout(
        "ellipsis-rust",
        &[
            ("main.rs", "mod a;\n#[cfg(test)]\nmod tests;\n"),
            (
                "a.rs",
                "\
/// Says \"Settings\u{2026}\" and waits...
pub fn said() -> [&'static str; 4] {
    log::warn!(\"Retrying {}\u{2026}\", 1);
    let _ = git.args([\"rev-list\", \"@{upstream}...HEAD\"]).arg(\"a...b\");
    [\"Settings\u{2026}\", \"Loading.... Done\", \"Wait\\u{2026}\", r#\"raw...\"#]
}
#[cfg(test)]
mod tests {
    const SAID: &str = \"Checking\u{2026}\";
}
#[test]
fn reads() {
    let _ = \"Reading...\";
}
",
            ),
            ("tests.rs", "const SAID: &str = \"Checking\u{2026}\";\n"),
        ],
    );
    scratch.write(
        "koyo-rs/koyo-tool/src/main.rs",
        "const USAGE: &str = \"usage: tool [ARG...]\";\n",
    );
    scratch.write(
        "koyo-rs/koyo-tool/src/bin/other.rs",
        "const SAID: &str = \"and 3 more\u{2026}\";\n",
    );
    scratch.write(
        "koyo-rs/koyo-tool/tests/cli.rs",
        "const SAID: &str = \"Checking\u{2026}\";\n",
    );
    scratch.write(
        "koyo-rs/koyo-tool/build.rs",
        "const SAID: &str = \"Building\u{2026}\";\n",
    );
    let run = scratch.run(&[]);
    assert_eq!(run.code, 1, "{}{}", run.stdout, run.stderr);
    assert_eq!(
        ellipses(&run),
        [
            "koyo-rs/koyo-tool/src/bin/other.rs:1:31: ellipsis: \
             const SAID: &str = \"and 3 more\u{2026}\";",
            "koyo-rs/koyo-tool/src/main.rs:1:38: ellipsis: \
             const USAGE: &str = \"usage: tool [ARG...]\";",
            &format!("koyo-rs/koyo/src/a.rs:5:15: ellipsis: {SAID}"),
            &format!("koyo-rs/koyo/src/a.rs:5:27: ellipsis: {SAID}"),
            &format!("koyo-rs/koyo/src/a.rs:5:44: ellipsis: {SAID}"),
            &format!("koyo-rs/koyo/src/a.rs:5:61: ellipsis: {SAID}"),
        ]
    );
    assert!(
        run.stdout.contains("\nTo fix ellipsis:\n"),
        "{}",
        run.stdout
    );
}

/// The agent host's source, the phone app's and the scripts a build carries are held to it:
/// their strings, and every word of a script, but not their comments or their tests.
#[test]
fn the_agent_host_the_phone_and_a_builds_scripts_have_no_ellipsis() {
    let scratch = checkout(
        "ellipsis-others",
        &[(
            "main.rs",
            "const SCRIPT: &str = include_str!(\"enrol/enrol.sh\");\n",
        )],
    );
    scratch.write(
        "koyo-rs/koyo/src/enrol/enrol.sh",
        "#!/bin/sh\n# Says what it does\u{2026}\nsay \"Downloading Koyo $version\u{2026}\"\necho Done...\n",
    );
    scratch.write(
        "koyo-rs/koyo/src/enrol/other.sh",
        "say \"Unused\u{2026}\"\n",
    );
    scratch.write(
        "koyo-js/koyo-agent-host/src/cut.ts",
        "/** Cuts it\u{2026} */\nexport const cut = (text: string): string => `${text}...`;\nexport const more = \"more\\u2026\";\n",
    );
    scratch.write(
        "koyo-js/koyo-agent-host/test/cut.test.ts",
        "export const said = \"Cut\u{2026}\";\n",
    );
    scratch.write(
        "koyo-swift/KoyoKit/Sources/KoyoKit/UI/Words.swift",
        "// Words\u{2026}\nenum Words {\n    static let join = \"Join\u{2026}\"\n    static let lines = 1...6\n}\n",
    );
    scratch.write(
        "koyo-swift/Koyo/KoyoApp.swift",
        "let said = \"\"\"\n    Starting...\n    \"\"\"\n",
    );
    scratch.write(
        "koyo-swift/KoyoKit/Tests/KoyoKitTests/PhoneTests.swift",
        "let said = \"Join\u{2026}\"\n",
    );
    let run = scratch.run(&[]);
    assert_eq!(run.code, 1, "{}{}", run.stdout, run.stderr);
    assert_eq!(
        ellipses(&run),
        [
            "koyo-js/koyo-agent-host/src/cut.ts:2:54: ellipsis: \
             export const cut = (text: string): string => `${text}...`;",
            "koyo-js/koyo-agent-host/src/cut.ts:3:26: ellipsis: \
             export const more = \"more\\u2026\";",
            "koyo-rs/koyo/src/enrol/enrol.sh:3:31: ellipsis: say \"Downloading Koyo $version\u{2026}\"",
            "koyo-rs/koyo/src/enrol/enrol.sh:4:10: ellipsis: echo Done...",
            "koyo-swift/Koyo/KoyoApp.swift:2:13: ellipsis: Starting...",
            "koyo-swift/KoyoKit/Sources/KoyoKit/UI/Words.swift:3:28: ellipsis: \
             static let join = \"Join\u{2026}\"",
        ]
    );
}

/// Strings with no ellipsis, two dots, ranges and doc comments' three leave the check quiet.
#[test]
fn strings_with_no_ellipsis_are_clean() {
    let run = checkout(
        "ellipsis-clean",
        &[(
            "main.rs",
            "\
/// Takes a moment...
fn main() {
    let _ = (\"Settings\", \"../up\", \"a..b\", 0..3, '\u{2026}');
}
",
        )],
    )
    .run(&[]);
    assert_eq!(
        (run.code, run.stdout.as_str(), run.stderr.as_str()),
        (0, "", "")
    );
}
