use koyo_gateway_control::{DeviceId, Release, System};

use super::*;

/// A member whose key is the byte `key`, then bytes `0x11`, this device when `key` is 0.
fn member(key: u8, name: &str, connected: bool, behind: Option<Behind>) -> Member {
    keyed(key, 0x11, name, connected, behind)
}

/// A member whose key is the byte `key`, bytes `0x11`, and the byte `last`.
fn keyed(key: u8, last: u8, name: &str, connected: bool, behind: Option<Behind>) -> Member {
    let mut bytes = [0x11; 32];
    bytes[0] = key;
    bytes[31] = last;
    Member {
        device: DeviceId::from_bytes(bytes),
        name: name.to_owned(),
        address: None,
        system: System::Linux,
        connected,
        this_device: key == 0,
        behind,
    }
}

fn needs(release: &str) -> Option<Release> {
    release.parse().ok()
}

#[test]
fn a_device_on_another_wire_number_says_which_side_needs_what() {
    let that = Behind::ThatDevice {
        needs: needs("1.9").unwrap(),
    };
    let this = Behind::ThisDevice {
        needs: needs("2.0").unwrap(),
    };
    let members = vec![
        member(2, "koyo-studio", true, Some(that)),
        member(0, "koyo-macbook", false, None),
        member(1, "buildbox", false, Some(this)),
    ];
    assert_eq!(
        super::super::command::devices(members),
        format!(
            "koyo-macbook  {THIS}\nbuildbox      {THIS} needs Koyo 2.0 or later\nkoyo-studio   \
             Needs Koyo 1.9 or later\n"
        )
    );
}

#[test]
fn a_device_is_named_by_its_name_or_by_eight_or_more_digits_of_its_key() {
    let members = vec![
        member(0, "koyo-macbook", false, None),
        member(1, "Felipe's iPhone", true, None),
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
    members.push(keyed(1, 0x12, "Felipe's iPad", false, None));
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
