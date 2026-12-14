//! The agent desktop (`desktop.proto`): its windows, looking at it, and waiting; acting on it
//! (`acts`).

mod acts;

use koyo_proto::app::v1 as pb;
use koyo_rpc::call::{Invalid, required};

use crate::convert::{all, given, narrow};
use crate::ops::desktop::{
    DesktopCloseInput, DesktopFocusInput, DesktopOpenInput, DesktopOpenOutput,
    DesktopScreenshotInput, DesktopScreenshotOutput, DesktopSnapshotInput, DesktopSnapshotOutput,
    DesktopTakeFocusInput, DesktopWaitInput, DesktopWaitOutput, DesktopWindow,
    DesktopWindowsOutput,
};
use crate::ops::image::Png;

impl From<DesktopWindow> for pb::DesktopWindow {
    fn from(value: DesktopWindow) -> Self {
        pb::DesktopWindow {
            id: value.window,
            pid: value.pid,
            app: value.app,
            title: value.title,
            frame: Some(pb::Region {
                x: value.x,
                y: value.y,
                width: value.width,
                height: value.height,
            }),
        }
    }
}

impl TryFrom<pb::DesktopWindow> for DesktopWindow {
    type Error = Invalid;

    fn try_from(value: pb::DesktopWindow) -> Result<Self, Invalid> {
        let frame = required(value.frame, "a window's frame")?;
        Ok(DesktopWindow {
            window: value.id,
            pid: value.pid,
            app: value.app,
            title: value.title,
            x: frame.x,
            y: frame.y,
            width: frame.width,
            height: frame.height,
        })
    }
}

fn windows(values: Vec<pb::DesktopWindow>) -> Result<Vec<DesktopWindow>, Invalid> {
    crate::convert::read_all(values)
}

impl TryFrom<DesktopOpenInput> for pb::OpenDesktopAppRequest {
    type Error = Invalid;

    fn try_from(value: DesktopOpenInput) -> Result<Self, Invalid> {
        Ok(pb::OpenDesktopAppRequest {
            app: value.app,
            file: value.file.unwrap_or_default(),
            args: value.args.unwrap_or_default(),
            persons_own: value.persons_own.unwrap_or_default(),
            consent: value.consent.unwrap_or_default(),
        })
    }
}

impl TryFrom<pb::OpenDesktopAppRequest> for DesktopOpenInput {
    type Error = Invalid;

    fn try_from(value: pb::OpenDesktopAppRequest) -> Result<Self, Invalid> {
        Ok(DesktopOpenInput {
            app: value.app,
            file: given(value.file),
            args: given(value.args),
            persons_own: given(value.persons_own),
            consent: given(value.consent),
        })
    }
}

impl From<DesktopOpenOutput> for pb::OpenDesktopAppResponse {
    fn from(value: DesktopOpenOutput) -> Self {
        pb::OpenDesktopAppResponse {
            app: value.app,
            pid: value.pid,
            windows: all(value.windows),
            lent: value.lent,
        }
    }
}

impl TryFrom<pb::OpenDesktopAppResponse> for DesktopOpenOutput {
    type Error = Invalid;

    fn try_from(value: pb::OpenDesktopAppResponse) -> Result<Self, Invalid> {
        Ok(DesktopOpenOutput {
            app: value.app,
            pid: value.pid,
            windows: windows(value.windows)?,
            lent: value.lent,
        })
    }
}

impl From<DesktopWindowsOutput> for pb::ListDesktopWindowsResponse {
    fn from(value: DesktopWindowsOutput) -> Self {
        pb::ListDesktopWindowsResponse {
            windows: all(value.windows),
        }
    }
}

impl TryFrom<pb::ListDesktopWindowsResponse> for DesktopWindowsOutput {
    type Error = Invalid;

    fn try_from(value: pb::ListDesktopWindowsResponse) -> Result<Self, Invalid> {
        Ok(DesktopWindowsOutput {
            windows: windows(value.windows)?,
        })
    }
}

impl TryFrom<DesktopScreenshotInput> for pb::ScreenshotDesktopRequest {
    type Error = Invalid;

    fn try_from(value: DesktopScreenshotInput) -> Result<Self, Invalid> {
        Ok(pb::ScreenshotDesktopRequest {
            window: value.window.unwrap_or_default(),
            scale: value.scale.map_or(0, u32::from),
        })
    }
}

impl TryFrom<pb::ScreenshotDesktopRequest> for DesktopScreenshotInput {
    type Error = Invalid;

    fn try_from(value: pb::ScreenshotDesktopRequest) -> Result<Self, Invalid> {
        Ok(DesktopScreenshotInput {
            window: given(value.window),
            scale: given(value.scale)
                .map(|scale| narrow(scale, "a scale"))
                .transpose()?,
        })
    }
}

impl From<DesktopScreenshotOutput> for pb::ScreenshotDesktopResponse {
    fn from(value: DesktopScreenshotOutput) -> Self {
        pb::ScreenshotDesktopResponse {
            png: value.data.into(),
            region: Some(pb::Region {
                x: value.x,
                y: value.y,
                width: value.width,
                height: value.height,
            }),
            scale: u32::from(value.scale),
        }
    }
}

impl TryFrom<pb::ScreenshotDesktopResponse> for DesktopScreenshotOutput {
    type Error = Invalid;

    fn try_from(value: pb::ScreenshotDesktopResponse) -> Result<Self, Invalid> {
        let region = required(value.region, "where the picture is")?;
        Ok(DesktopScreenshotOutput {
            mime_type: Png,
            data: value.png.into(),
            x: region.x,
            y: region.y,
            width: region.width,
            height: region.height,
            scale: narrow(value.scale, "a scale")?,
        })
    }
}

impl TryFrom<DesktopSnapshotInput> for pb::SnapshotDesktopRequest {
    type Error = Invalid;

    fn try_from(value: DesktopSnapshotInput) -> Result<Self, Invalid> {
        Ok(pb::SnapshotDesktopRequest {
            window: value.window.unwrap_or_default(),
            interactive: value.interactive.unwrap_or_default(),
            menus: value.menus.unwrap_or_default(),
        })
    }
}

impl TryFrom<pb::SnapshotDesktopRequest> for DesktopSnapshotInput {
    type Error = Invalid;

    fn try_from(value: pb::SnapshotDesktopRequest) -> Result<Self, Invalid> {
        Ok(DesktopSnapshotInput {
            window: given(value.window),
            interactive: given(value.interactive),
            menus: given(value.menus),
        })
    }
}

impl From<DesktopSnapshotOutput> for pb::SnapshotDesktopResponse {
    fn from(value: DesktopSnapshotOutput) -> Self {
        pb::SnapshotDesktopResponse {
            tree: value.tree,
            elements: value.elements,
            truncated: value.truncated,
        }
    }
}

impl TryFrom<pb::SnapshotDesktopResponse> for DesktopSnapshotOutput {
    type Error = Invalid;

    fn try_from(value: pb::SnapshotDesktopResponse) -> Result<Self, Invalid> {
        Ok(DesktopSnapshotOutput {
            tree: value.tree,
            elements: value.elements,
            truncated: value.truncated,
        })
    }
}

impl TryFrom<DesktopFocusInput> for pb::FocusDesktopWindowRequest {
    type Error = Invalid;

    fn try_from(value: DesktopFocusInput) -> Result<Self, Invalid> {
        Ok(pb::FocusDesktopWindowRequest {
            window: value.window,
        })
    }
}

impl TryFrom<pb::FocusDesktopWindowRequest> for DesktopFocusInput {
    type Error = Invalid;

    fn try_from(value: pb::FocusDesktopWindowRequest) -> Result<Self, Invalid> {
        Ok(DesktopFocusInput {
            window: value.window,
        })
    }
}

impl TryFrom<DesktopTakeFocusInput> for pb::TakeDesktopFocusRequest {
    type Error = Invalid;

    fn try_from(value: DesktopTakeFocusInput) -> Result<Self, Invalid> {
        Ok(pb::TakeDesktopFocusRequest {
            window: value.window.unwrap_or_default(),
            consent: value.consent.unwrap_or_default(),
        })
    }
}

impl TryFrom<pb::TakeDesktopFocusRequest> for DesktopTakeFocusInput {
    type Error = Invalid;

    fn try_from(value: pb::TakeDesktopFocusRequest) -> Result<Self, Invalid> {
        Ok(DesktopTakeFocusInput {
            window: given(value.window),
            consent: given(value.consent),
        })
    }
}

impl TryFrom<DesktopWaitInput> for pb::WaitForDesktopRequest {
    type Error = Invalid;

    fn try_from(value: DesktopWaitInput) -> Result<Self, Invalid> {
        Ok(pb::WaitForDesktopRequest {
            quiet_ms: value.quiet_ms.unwrap_or_default(),
            timeout_ms: value.timeout_ms.unwrap_or_default(),
        })
    }
}

impl TryFrom<pb::WaitForDesktopRequest> for DesktopWaitInput {
    type Error = Invalid;

    fn try_from(value: pb::WaitForDesktopRequest) -> Result<Self, Invalid> {
        Ok(DesktopWaitInput {
            quiet_ms: given(value.quiet_ms),
            timeout_ms: given(value.timeout_ms),
        })
    }
}

impl From<DesktopWaitOutput> for pb::WaitForDesktopResponse {
    fn from(value: DesktopWaitOutput) -> Self {
        pb::WaitForDesktopResponse {
            still: value.still,
            took_ms: value.millis,
        }
    }
}

impl TryFrom<pb::WaitForDesktopResponse> for DesktopWaitOutput {
    type Error = Invalid;

    fn try_from(value: pb::WaitForDesktopResponse) -> Result<Self, Invalid> {
        Ok(DesktopWaitOutput {
            still: value.still,
            millis: value.took_ms,
        })
    }
}

impl TryFrom<DesktopCloseInput> for pb::CloseOnDesktopRequest {
    type Error = Invalid;

    fn try_from(value: DesktopCloseInput) -> Result<Self, Invalid> {
        use pb::close_on_desktop_request::What;
        let what = match (value.window, value.pid) {
            (Some(window), None) => What::Window(window),
            (None, Some(pid)) => What::Pid(pid),
            _ => return Err(Invalid("give `window` or `pid`, one of them".to_owned())),
        };
        Ok(pb::CloseOnDesktopRequest { what: Some(what) })
    }
}

impl TryFrom<pb::CloseOnDesktopRequest> for DesktopCloseInput {
    type Error = Invalid;

    fn try_from(value: pb::CloseOnDesktopRequest) -> Result<Self, Invalid> {
        use pb::close_on_desktop_request::What;
        Ok(match required(value.what, "what to close")? {
            What::Window(window) => DesktopCloseInput {
                window: Some(window),
                pid: None,
            },
            What::Pid(pid) => DesktopCloseInput {
                window: None,
                pid: Some(pid),
            },
        })
    }
}
