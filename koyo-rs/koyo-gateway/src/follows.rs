//! Whom each host follows (`docs/hosts.md` 5.2): a record of kind `follows`
//! (`koyo_gateway_control::kinds::FOLLOWS`), named after the host, whose value is its main
//! machine's device id as its text: the device whose code it joined the pool with from its
//! command line, which it records as it joins so ([`writing`]), and again with another device's
//! code. A device that follows one is a host, and keeps Koyo's copies of that one's harnesses;
//! a device some member of the pool follows records its harnesses and its listed files, and only
//! then, so a device no one follows, one about to become a host among them, records nothing of
//! the person's. A host's record goes with it as it leaves the pool, so the device it followed
//! stops recording once the last host following it leaves or follows another; what it recorded
//! stays, read by no one.

use koyo_gateway_control::kinds::FOLLOWS;
use koyo_gateway_control::{Bytes, DeviceId, Key, Record, Value};

use crate::following::HeldRecords;
use crate::gateway::{Over, Writing};

/// The record that `host` follows `main`.
pub fn writing(host: DeviceId, main: DeviceId) -> Result<Writing, String> {
    Ok(Writing {
        key: Key {
            kind: FOLLOWS,
            name: host.to_string().parse()?,
        },
        value: Value::Bytes(Bytes::try_from(main.to_string().into_bytes())?),
        contents: None,
        changed: None,
        over: Over::Held,
    })
}

/// The main machine `record`, of whom a host follows, names; none for a removal, or a value no
/// device wrote.
pub fn main_in(record: &Record) -> Option<DeviceId> {
    std::str::from_utf8(record.value().bytes()?).ok()?.parse().ok()
}

/// The main machine `device` follows, as the records `held` say; none for a device that follows
/// none.
pub fn main_of(held: &HeldRecords, device: DeviceId) -> Option<DeviceId> {
    main_in(held.get(&FOLLOWS, &device.to_string())?)
}

/// Whether some member of the pool follows `device`, as the records `held` say.
pub fn is_followed(held: &HeldRecords, device: DeviceId) -> bool {
    (held.of_kind(&FOLLOWS)).any(|(_, record)| main_in(record) == Some(device))
}
