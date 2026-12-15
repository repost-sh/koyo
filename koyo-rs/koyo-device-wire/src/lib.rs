//! What the two sides of a device in Koyo agree on (`docs/devices.md` 7): the link between the
//! app and the host of one device, a simulator or an iPhone or iPad. The framing and the shapes
//! are the agent desktop's (`koyo_desk_wire`); the messages are the device's own. No UI and no
//! Apple frameworks, so all of it is tested here.

pub mod ask;
pub mod input;
pub mod link;
pub mod process;
pub mod real;

use std::path::PathBuf;

/// The environment a host is started with: the descriptor its end of the link is on, and the
/// secret its first message must carry back.
pub const ENV_SOCKET_FD: &str = "KOYO_DEVICE_SOCKET_FD";
pub const ENV_TOKEN: &str = "KOYO_DEVICE_TOKEN";

/// The first Xcode Koyo's devices run with.
pub const XCODE: u32 = 27;
/// What every surface of the feature says when Xcode is missing or too old.
pub const NEEDS_XCODE: &str = "Koyo's devices need Xcode 27 or later.";

/// The developer folder `DEVELOPER_DIR` names, which Xcode's tools take in place of the one
/// `xcode-select` selects; `None` where it's unset or empty, as they take it. Read the same by
/// the app and a device's host, and only by an absolute path: a relative one would name a folder
/// from wherever each process works, and the app works in its data folder.
///
/// # Errors
/// When it's set to a path that isn't absolute, said in a sentence.
pub fn developer_dir() -> Result<Option<PathBuf>, String> {
    let Some(dir) = std::env::var_os("DEVELOPER_DIR").filter(|dir| !dir.is_empty()) else {
        return Ok(None);
    };
    let dir = PathBuf::from(dir);
    if dir.is_absolute() {
        return Ok(Some(dir));
    }
    Err(format!(
        "DEVELOPER_DIR is {}, not an absolute path",
        dir.display()
    ))
}

/// The file in the hosts' state folder whose lock a device's host holds for as long as it runs:
/// one host to a device, and the app's sweep of leftovers keeps off a device that has one.
pub fn lock_name(udid: &str) -> String {
    format!("{udid}.lock")
}

pub use ask::{Act, Ask, Press, Spot};
pub use input::{Button, Edge, Finger, Input, Orientation};
pub use koyo_desk_wire::{Point, Rect, Size, read_frame, write_frame};
pub use link::{
    Answer, App, Change, FromHost, LogLevel, Mark, Missing, PROTOCOL, PixelSize, Refusal,
    RefusalCode, RequestId, Screen, Source, State, Step, ToHost,
};
