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

fn joined(code: JoinCode, end_terminals: bool) -> Asked {
    Asked::Join {
        code,
        end_terminals,
    }
}

#[test]
fn a_join_that_names_no_code_is_answered_with_the_usage() {
    let usage = parse(words(&["join", "100.101.102.103", "4821 993"])).unwrap_err();
    assert!(usage.starts_with("usage: koyo remote on"), "{usage}");
}

#[test]
fn each_command_reads_its_words_and_the_word_that_lets_terminals_end_where_it_takes_it() {
    let end = "--end-terminals";
    let given = [
        (
            &["on"][..],
            Asked::On {
                end_terminals: false,
            },
        ),
        (
            &["on", end],
            Asked::On {
                end_terminals: true,
            },
        ),
        (
            &["off"],
            Asked::Off {
                end_terminals: false,
            },
        ),
        (
            &[end, "off"],
            Asked::Off {
                end_terminals: true,
            },
        ),
        (&["code"], Asked::Code),
        (&["devices"], Asked::Devices),
        (
            &["remove", "Felipe's iPhone"],
            Asked::Remove {
                device: "Felipe's iPhone".into(),
                end_terminals: false,
            },
        ),
        (
            &["remove", "Felipe's", "iPhone", end],
            Asked::Remove {
                device: "Felipe's iPhone".into(),
                end_terminals: true,
            },
        ),
    ];
    for (words_given, asked) in given {
        assert_eq!(parse(words(words_given)), Ok(asked), "{words_given:?}");
    }
    assert_eq!(
        parse(words(&["join", "100.101.102.103", "4821", "9937", end])),
        Ok(joined(code("100.101.102.103:6278"), true))
    );
    for refused in [
        &[][..],
        &["status"],
        &["on", "now"],
        &["code", end],
        &["devices", end],
        &["remove"],
        &["remove", end],
    ] {
        assert!(parse(words(refused)).is_err(), "{refused:?}");
    }
}
