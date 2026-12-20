use super::*;

fn words(words: &[&str]) -> Vec<String> {
    words.iter().map(|word| (*word).to_owned()).collect()
}

fn code(address: &str) -> JoinCode {
    JoinCode {
        address: address.parse().unwrap(),
        secret: "4821 9937".parse().unwrap(),
    }
}

#[test]
fn a_join_that_names_no_code_is_answered_with_the_usage() {
    let usage = parse(words(&["join", "100.101.102.103", "4821 993"])).unwrap_err();
    assert!(usage.starts_with("usage: koyo remote on"), "{usage}");
}

#[test]
fn each_command_reads_its_words() {
    let given = [
        (&["on"][..], Asked::On),
        (&["off"], Asked::Off),
        (&["code"], Asked::Code),
        (&["devices"], Asked::Devices),
        (
            &["remove", "Felipe's iPhone"],
            Asked::Remove {
                device: "Felipe's iPhone".into(),
            },
        ),
        (
            &["remove", "Felipe's", "iPhone"],
            Asked::Remove {
                device: "Felipe's iPhone".into(),
            },
        ),
        (
            &["join", "100.101.102.103", "4821", "9937"],
            Asked::Join {
                code: code("100.101.102.103:6278"),
            },
        ),
    ];
    for (words_given, asked) in given {
        assert_eq!(parse(words(words_given)), Ok(asked), "{words_given:?}");
    }
    for refused in [&[][..], &["status"], &["on", "now"], &["remove"]] {
        assert!(parse(words(refused)).is_err(), "{refused:?}");
    }
}
