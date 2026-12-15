//! A stand-in for the gateway's feed, for the tests and the visual check: remote access read as
//! off, snapshots made up to show each state of the page, this Mac alone or among a phone that's
//! connected, a computer that's offline and one that runs another build, and an update of a
//! device where it stands. Each device runs this app's build unless it's said to run another.

use std::net::SocketAddr;

use gpui_kit::{App, Entity};
use koyo_gateway_control::{Build, DeviceId, Listening, Member, Snapshot, Status, System};
use koyo_host::remote::State;

use super::{RemoteAccess, Updating};

/// Where this Mac's gateway listens, as the spec writes it.
pub fn address() -> SocketAddr {
    SocketAddr::from(([100, 101, 102, 103], koyo_gateway_control::DEFAULT_PORT))
}

/// This app's build, which a device of the stand-in's runs unless it's said to run another.
pub fn this_build() -> Result<Build, String> {
    Ok(Build {
        release: env!("CARGO_PKG_VERSION").parse()?,
        commit: koyo_host::COMMIT.parse()?,
    })
}

/// A build of Koyo 1.9.0, another than this app's.
pub fn another_build() -> Result<Build, String> {
    Ok(Build {
        release: "1.9.0".parse()?,
        commit: "3a1f2b3c4d5e6f708192a3b4c5d6e7f801234567".parse()?,
    })
}

/// A device whose key starts with the byte `key`, this Mac when it's 0, running `build`.
pub fn member(key: u8, name: &str, connected: bool, build: Build) -> Member {
    let mut bytes = [0x11; 32];
    bytes[0] = key;
    Member {
        device: DeviceId::from_bytes(bytes),
        name: name.to_owned(),
        address: (key != 2).then(address),
        system: System::MacOs,
        build,
        connected,
        this_device: key == 0,
    }
}

/// This Mac.
pub fn this_mac() -> Result<Member, String> {
    Ok(member(0, "koyo-macbook", true, this_build()?))
}

/// The gateway listening as `listening`, keeping the Mac awake, with `members`, this Mac having
/// joined no pool with a code, showing none.
pub fn snapshot(listening: Listening, members: Vec<Member>) -> Result<Snapshot, String> {
    let this = this_mac()?;
    Ok(Snapshot {
        status: Status {
            device: this.device,
            name: this.name,
            listening,
            stay_awake: Some(true),
        },
        members,
        joins: 0,
        admitted: Vec::new(),
        code: None,
    })
}

/// This Mac alone, listening at [`address`].
pub fn alone() -> Result<Snapshot, String> {
    snapshot(Listening::At(vec![address()]), vec![this_mac()?])
}

/// This Mac with Tailscale's interface gone.
pub fn no_tailscale() -> Result<Snapshot, String> {
    snapshot(Listening::Absent, vec![this_mac()?])
}

/// This Mac, a phone that's connected, a computer that's offline, and one that runs Koyo 1.9.0.
pub fn among_three() -> Result<Snapshot, String> {
    let ours = this_build()?;
    snapshot(
        Listening::At(vec![address()]),
        vec![
            member(3, "koyo-studio", true, another_build()?),
            this_mac()?,
            member(2, "Felipe's iPhone", true, ours.clone()),
            member(1, "buildbox", false, ours),
        ],
    )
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
