//! A stand-in for the gateway's feed, for the tests and the visual check: remote access read as
//! off, snapshots made up to show each state of the page, this Mac alone or among a phone that's
//! connected, a computer that's offline and one that needs a newer Koyo, and an update of a
//! device where it stands.

use std::net::SocketAddr;

use gpui_kit::{App, Entity};
use koyo_gateway_control::{Behind, DeviceId, Listening, Member, Snapshot, Status, System};
use koyo_host::remote::State;

use super::{RemoteAccess, Updating};

/// Where this Mac's gateway listens, as the spec writes it.
pub fn address() -> SocketAddr {
    SocketAddr::from(([100, 101, 102, 103], koyo_gateway_control::DEFAULT_PORT))
}

/// A device whose key starts with the byte `key`, this Mac when it's 0.
pub fn member(key: u8, name: &str, connected: bool, behind: Option<Behind>) -> Member {
    let mut bytes = [0x11; 32];
    bytes[0] = key;
    Member {
        device: DeviceId::from_bytes(bytes),
        name: name.to_owned(),
        address: (key != 2).then(address),
        system: System::MacOs,
        connected,
        this_device: key == 0,
        behind,
    }
}

/// This Mac.
pub fn this_mac() -> Member {
    member(0, "koyo-macbook", true, None)
}

/// The gateway listening as `listening`, keeping the Mac awake, with `members`, this Mac having
/// joined no pool with a code.
pub fn snapshot(listening: Listening, members: Vec<Member>) -> Snapshot {
    Snapshot {
        status: Status {
            device: this_mac().device,
            name: this_mac().name,
            listening,
            stay_awake: Some(true),
        },
        members,
        joins: 0,
        admitted: Vec::new(),
    }
}

/// This Mac alone, listening at [`address`].
pub fn alone() -> Snapshot {
    snapshot(Listening::At(vec![address()]), vec![this_mac()])
}

/// This Mac with Tailscale's interface gone.
pub fn no_tailscale() -> Snapshot {
    snapshot(Listening::Absent, vec![this_mac()])
}

/// This Mac, a phone that's connected, a computer that's offline, and one that needs Koyo 1.9.
pub fn among_three() -> Result<Snapshot, String> {
    let needs = Behind::ThatDevice {
        needs: "1.9".parse()?,
    };
    Ok(snapshot(
        Listening::At(vec![address()]),
        vec![
            member(3, "koyo-studio", true, Some(needs)),
            this_mac(),
            member(2, "Felipe's iPhone", true, None),
            member(1, "buildbox", false, None),
        ],
    ))
}

/// Remote access read as off.
pub fn off(access: &Entity<RemoteAccess>, cx: &mut App) {
    access.update(cx, |access, cx| access.read_as(Ok(State::Off), cx));
}

/// Remote access read as on, the gateway standing as `status`, before its feed lists the devices.
#[cfg(test)]
pub fn on(access: &Entity<RemoteAccess>, status: Status, cx: &mut App) {
    access.update(cx, |access, cx| access.read_as(Ok(State::On(status)), cx));
}

/// `device` asked to update, standing as `updating`.
pub fn updating(access: &Entity<RemoteAccess>, device: DeviceId, updating: Updating, cx: &mut App) {
    access.update(cx, |access, cx| {
        access.updating.insert(device, updating);
        cx.notify();
    });
}

/// Adding a server over SSH reads as `adds`.
#[cfg(feature = "visual-check")]
pub fn adds(access: &Entity<RemoteAccess>, adds: super::enrolment::Adds, cx: &mut App) {
    access.update(cx, |access, cx| {
        access.adds = adds;
        cx.notify();
    });
}

/// A switch of remote access under way, to `on`.
#[cfg(test)]
pub fn switching(access: &Entity<RemoteAccess>, on: bool, cx: &mut App) {
    access.update(cx, |access, cx| {
        access.switching = Some(on);
        cx.notify();
    });
}

/// The switch under way done, remote access read after it as `state`.
#[cfg(test)]
pub fn switched(access: &Entity<RemoteAccess>, state: State, cx: &mut App) {
    access.update(cx, |access, cx| {
        access.switched(Ok((Ok(()), Ok(state))), cx);
    });
}
