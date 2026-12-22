use super::command::held;
use super::*;

const SHA256: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
const COMMIT: &str = "3a1f2b3c3a1f2b3c3a1f2b3c3a1f2b3c3a1f2b3c";

fn words(words: &[&str]) -> Vec<String> {
    words.iter().map(|word| (*word).to_owned()).collect()
}

#[test]
fn the_words_are_a_version_a_commit_an_https_folder_a_hash_and_a_size() {
    let asked = parse(words(&[
        "0.3.0",
        COMMIT,
        "https://koyo.test/v0.3.0/",
        SHA256,
        "52428800",
    ]));
    let asked = asked.unwrap();
    assert_eq!(
        (
            asked.version(),
            asked.folder(),
            asked.address(),
            asked.sha256(),
            asked.bytes(),
            asked.end_terminals()
        ),
        (
            "0.3.0",
            format!("0.3.0-{COMMIT}"),
            "https://koyo.test/v0.3.0",
            SHA256,
            52_428_800,
            false
        )
    );
    let told = parse(words(&[
        "--end-terminals",
        "0.3.0",
        COMMIT,
        "https://koyo.test",
        SHA256,
        "1",
    ]));
    assert!(told.is_ok_and(|asked| asked.end_terminals()));
}

#[test]
fn a_release_is_fetched_over_https_alone() {
    for address in [
        "http://koyo.test/v0.3.0",
        "ftp://koyo.test",
        "koyo.test",
        "https://",
        "file:///tmp",
    ] {
        assert_eq!(
            parse(words(&["0.3.0", COMMIT, address, SHA256, "1"])),
            Err(format!(
                "Koyo fetches a release over HTTPS alone, and {address} isn't an https:// address."
            )),
        );
    }
}

#[test]
fn words_that_arent_a_version_a_commit_a_hash_or_a_size_are_refused() {
    let usage = "usage: koyo update <version> <commit> <address> <sha256> <bytes> [--end-terminals]";
    for (given, refused) in [
        (vec!["0.3.0", COMMIT, "https://koyo.test", SHA256], usage.to_owned()),
        (
            vec!["0.3.0", "3a1f", "https://koyo.test", SHA256, "1"],
            "3a1f isn't a commit's full hash.".to_owned(),
        ),
        (
            vec!["../0", COMMIT, "https://koyo.test", SHA256, "1"],
            "../0 isn't a version of Koyo's.".to_owned(),
        ),
        (
            vec!["0.3", COMMIT, "https://koyo.test", &SHA256[1..], "1"],
            format!("{} isn't a SHA-256 in lowercase hex.", &SHA256[1..]),
        ),
        (
            vec!["0.3", COMMIT, "https://koyo.test", &SHA256.to_uppercase(), "1"],
            format!(
                "{} isn't a SHA-256 in lowercase hex.",
                SHA256.to_uppercase()
            ),
        ),
        (
            vec!["0.3", COMMIT, "https://koyo.test", SHA256, "0"],
            "0 isn't what an artifact of Koyo's weighs.".to_owned(),
        ),
        (
            vec!["0.3", COMMIT, "https://koyo.test", SHA256, "9663676417"],
            "9663676417 isn't what an artifact of Koyo's weighs.".to_owned(),
        ),
    ] {
        assert_eq!(parse(words(&given)), Err(refused), "{given:?}");
    }
}

#[test]
fn an_update_held_names_the_terminals_and_the_chats_it_would_end() {
    let terminals = [
        Terminal {
            title: "build".to_owned(),
            folder: "/home/ana/app".to_owned(),
        },
        Terminal {
            title: "server".to_owned(),
            folder: "/home/ana".to_owned(),
        },
    ];
    let chats = ["Fix the login".to_owned()];
    assert_eq!(
        held(&terminals, &chats),
        "Updating Koyo ends the terminals running here:\n  build   /home/ana/app\n  server  \
         /home/ana\nand the chats at work here:\n  Fix the login\nAdd --end-terminals to go ahead."
    );
    assert_eq!(
        held(&[], &chats),
        "Updating Koyo ends the chats at work here:\n  Fix the login\nAdd --end-terminals to go \
         ahead."
    );
}
