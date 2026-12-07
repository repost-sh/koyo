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
fn a_join_takes_the_code_as_a_person_reads_it_or_as_a_qr_code_carries_it() {
    let default = code("100.101.102.103:6278");
    let other_port = code("100.101.102.103:7000");
    let ipv6 = code("[fd7a:115c:a1e0::7b01:6f2c]:6278");
    for (given, code) in [
        (&["100.101.102.103", "4821 9937"][..], default),
        (&["100.101.102.103", "4821", "9937"], default),
        (&["100.101.102.103", "48219937"], default),
        (&["100.101.102.103:6278", "4821 9937"], default),
        (&["100.101.102.103:7000", "4821", "9937"], other_port),
        (&["100.101.102.103:7000", "48219937"], other_port),
        (&["fd7a:115c:a1e0::7b01:6f2c", "4821 9937"], ipv6),
        (&["[fd7a:115c:a1e0::7b01:6f2c]:6278", "48219937"], ipv6),
        (&["KOYO:100.101.102.103:6278/48219937"], default),
        (&["KOYO:100.101.102.103:7000/48219937"], other_port),
        (&["KOYO:[FD7A:115C:A1E0::7B01:6F2C]:6278/48219937"], ipv6),
        (&["100.101.102.103 · 4821 9937"], default),
        (&["100.101.102.103", "·", "4821", "9937"], default),
    ] {
        let asked = parse(words(&[&["join"][..], given].concat()));
        assert_eq!(asked, Ok(joined(code, false)), "{given:?}");
    }
}

#[test]
fn a_join_that_names_no_code_is_answered_with_the_usage() {
    for given in [
        &[][..],
        &["100.101.102.103"],
        &["100.101.102.103", "4821 993"],
        &["100.101.102.103", "4821", "99a7"],
        &["koyo-studio", "4821 9937"],
        &["4821 9937", "100.101.102.103"],
        &["koyo:100.101.102.103:6278/48219937"],
        &["KOYO:100.101.102.103/48219937"],
    ] {
        let usage = parse(words(&[&["join"][..], given].concat())).unwrap_err();
        assert!(usage.starts_with("usage: koyo remote on"), "{given:?}");
    }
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
