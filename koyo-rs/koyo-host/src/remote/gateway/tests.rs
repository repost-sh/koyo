use koyo_gateway_control::{Build, DeviceId, System};

use super::*;

/// A member whose key is the byte `key`, then bytes `0x11`, this device when `key` is 0.
fn member(key: u8, name: &str, connected: bool) -> Member {
    keyed(key, 0x11, name, connected)
}

/// A member whose key is the byte `key`, bytes `0x11`, and the byte `last`.
fn keyed(key: u8, last: u8, name: &str, connected: bool) -> Member {
    let mut bytes = [0x11; 32];
    bytes[0] = key;
    bytes[31] = last;
    Member {
        device: DeviceId::from_bytes(bytes),
        name: name.to_owned(),
        address: None,
        system: System::Linux,
        build: Build {
            release: "1.9.0".parse().unwrap(),
            commit: "3a1f2b3c4d5e6f708192a3b4c5d6e7f801234567".parse().unwrap(),
        },
        connected,
        this_device: key == 0,
    }
}

#[test]
fn a_device_is_named_by_its_name_or_by_eight_or_more_digits_of_its_key() {
    let members = vec![
        member(0, "koyo-macbook", false),
        member(1, "Felipe's iPhone", true),
    ];
    let key = members[1].device.to_string();
    for given in [
        "Felipe's iPhone",
        &key[..8],
        &key[..20],
        &key.to_uppercase(),
    ] {
        assert_eq!(named(&members, given), Ok(&members[1]), "{given}");
    }
    for given in ["felipe's iphone", "Felipe", &key[..7], "koyo"] {
        assert_eq!(
            named(&members, given),
            Err(format!(
                "None of your devices is called {given}. koyo remote devices lists them."
            ))
        );
    }
    let mut members = members;
    members.push(keyed(1, 0x12, "Felipe's iPad", false));
    assert_eq!(
        named(&members, &key[..8]),
        Err(format!(
            "More than one device's key starts with {}. koyo remote devices shows how each \
             starts.",
            &key[..8]
        ))
    );
    assert_eq!(named(&members, &key), Ok(&members[1]));
}
