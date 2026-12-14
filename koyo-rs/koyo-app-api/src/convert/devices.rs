//! The devices (`devices.proto`): what they are, opening and looking at them; acting on their
//! screens (`acts`); their apps, and closing them (`apps`).

mod acts;
mod apps;

use koyo_proto::app::v1 as pb;
use koyo_rpc::call::Invalid;

use crate::convert::{all, chosen, enumerated, enumeration, given, narrow, number, read_all};
use crate::ops::device::{
    DeviceInfo, DeviceKind, DeviceListOutput, DeviceOpenInput, DeviceOpenOutput, DeviceScreen,
    DeviceScreenshotInput, DeviceScreenshotOutput, DeviceSnapshotInput, DeviceSnapshotOutput,
    DeviceState, DeviceWaitInput, DeviceWaitOutput, Facing, SnapshotSource, StartStep,
};
use crate::ops::image::Png;
use crate::ops::shared::PaneId;

enumeration!(DeviceKind => DeviceKind {
    Simulator => Simulator,
    Device => Connected,
});

enumeration!(DeviceState {
    Off,
    Starting,
    Ready,
    Locked,
    Gone,
    NeedsPerson,
    Failed,
});

enumeration!(StartStep {
    Booting,
    FirstBoot,
    Picture,
    Input,
});

enumeration!(Facing {
    Portrait,
    PortraitUpsideDown,
    LandscapeLeft,
    LandscapeRight,
});

enumeration!(SnapshotSource {
    Accessibility,
    Text
});

/// The device a call names by its id or its tab's pane, or neither: both is [`Invalid`].
pub(crate) fn target(
    device: Option<String>,
    pane: Option<PaneId>,
) -> Result<Option<pb::DeviceTarget>, Invalid> {
    use pb::device_target::Which;
    let which = match (device, pane) {
        (None, None) => return Ok(None),
        (Some(device), None) => Which::Device(device),
        (None, Some(pane)) => Which::Pane(pane),
        (Some(_), Some(_)) => {
            return Err(Invalid("give `device` or `pane`, not both".to_owned()));
        }
    };
    Ok(Some(pb::DeviceTarget { which: Some(which) }))
}

/// The device a call names, as the values' `device` and `pane`.
pub(crate) fn target_fields(target: Option<pb::DeviceTarget>) -> (Option<String>, Option<PaneId>) {
    use pb::device_target::Which;
    match target.and_then(|target| target.which) {
        None => (None, None),
        Some(Which::Device(device)) => (Some(device), None),
        Some(Which::Pane(pane)) => (None, Some(pane)),
    }
}

impl From<DeviceScreen> for pb::DeviceScreen {
    fn from(value: DeviceScreen) -> Self {
        pb::DeviceScreen {
            width: value.width,
            height: value.height,
            scale: value.scale,
            facing: i32::from(pb::Facing::from(value.orientation)),
        }
    }
}

impl TryFrom<pb::DeviceScreen> for DeviceScreen {
    type Error = Invalid;

    fn try_from(value: pb::DeviceScreen) -> Result<Self, Invalid> {
        Ok(DeviceScreen {
            width: value.width,
            height: value.height,
            scale: value.scale,
            orientation: enumerated::<pb::Facing, _>(value.facing, "which way it faces")?,
        })
    }
}

impl From<DeviceInfo> for pb::Device {
    fn from(value: DeviceInfo) -> Self {
        pb::Device {
            id: value.device,
            name: value.name,
            kind: i32::from(pb::DeviceKind::from(value.kind)),
            system: value.system,
            state: i32::from(pb::DeviceState::from(value.state)),
            missing: value.missing.unwrap_or_default(),
            pane: value.pane.unwrap_or_default(),
            controller: value.controller.map(Into::into),
            screen: value.screen.map(Into::into),
            set: value.set.unwrap_or_default(),
        }
    }
}

impl TryFrom<pb::Device> for DeviceInfo {
    type Error = Invalid;

    fn try_from(value: pb::Device) -> Result<Self, Invalid> {
        Ok(DeviceInfo {
            device: value.id,
            name: value.name,
            kind: enumerated::<pb::DeviceKind, _>(value.kind, "what the device is")?,
            system: value.system,
            state: enumerated::<pb::DeviceState, _>(value.state, "how the device stands")?,
            missing: given(value.missing),
            pane: given(value.pane),
            controller: value.controller.map(TryInto::try_into).transpose()?,
            screen: value.screen.map(TryInto::try_into).transpose()?,
            set: given(value.set),
        })
    }
}

impl From<DeviceListOutput> for pb::ListDevicesResponse {
    fn from(value: DeviceListOutput) -> Self {
        pb::ListDevicesResponse {
            devices: all(value.devices),
        }
    }
}

impl TryFrom<pb::ListDevicesResponse> for DeviceListOutput {
    type Error = Invalid;

    fn try_from(value: pb::ListDevicesResponse) -> Result<Self, Invalid> {
        Ok(DeviceListOutput {
            devices: read_all(value.devices)?,
        })
    }
}

impl TryFrom<DeviceOpenInput> for pb::OpenDeviceRequest {
    type Error = Invalid;

    fn try_from(value: DeviceOpenInput) -> Result<Self, Invalid> {
        use pb::open_device_request::Which;
        let which = match (value.device, value.model) {
            (None, None) => None,
            (Some(device), None) => Some(Which::Device(device)),
            (None, Some(model)) => Some(Which::Model(model)),
            (Some(_), Some(_)) => {
                return Err(Invalid("give `device` or `model`, not both".to_owned()));
            }
        };
        Ok(pb::OpenDeviceRequest { which })
    }
}

impl TryFrom<pb::OpenDeviceRequest> for DeviceOpenInput {
    type Error = Invalid;

    fn try_from(value: pb::OpenDeviceRequest) -> Result<Self, Invalid> {
        use pb::open_device_request::Which;
        Ok(match value.which {
            None => DeviceOpenInput {
                device: None,
                model: None,
            },
            Some(Which::Device(device)) => DeviceOpenInput {
                device: Some(device),
                model: None,
            },
            Some(Which::Model(model)) => DeviceOpenInput {
                device: None,
                model: Some(model),
            },
        })
    }
}

impl From<DeviceOpenOutput> for pb::OpenDeviceResponse {
    fn from(value: DeviceOpenOutput) -> Self {
        pb::OpenDeviceResponse {
            device: value.device,
            name: value.name,
            pane: value.pane,
            ready: value.ready,
            step: number::<_, pb::StartStep>(value.step),
            screen: value.screen.map(Into::into),
        }
    }
}

impl TryFrom<pb::OpenDeviceResponse> for DeviceOpenOutput {
    type Error = Invalid;

    fn try_from(value: pb::OpenDeviceResponse) -> Result<Self, Invalid> {
        Ok(DeviceOpenOutput {
            device: value.device,
            name: value.name,
            pane: value.pane,
            ready: value.ready,
            step: chosen::<pb::StartStep, _>(value.step, "where the start is")?,
            screen: value.screen.map(TryInto::try_into).transpose()?,
        })
    }
}

impl TryFrom<DeviceScreenshotInput> for pb::ScreenshotDeviceRequest {
    type Error = Invalid;

    fn try_from(value: DeviceScreenshotInput) -> Result<Self, Invalid> {
        Ok(pb::ScreenshotDeviceRequest {
            target: target(value.device, value.pane)?,
            scale: value.scale.map_or(0, u32::from),
        })
    }
}

impl TryFrom<pb::ScreenshotDeviceRequest> for DeviceScreenshotInput {
    type Error = Invalid;

    fn try_from(value: pb::ScreenshotDeviceRequest) -> Result<Self, Invalid> {
        let (device, pane) = target_fields(value.target);
        Ok(DeviceScreenshotInput {
            device,
            pane,
            scale: given(value.scale)
                .map(|scale| narrow(scale, "a scale"))
                .transpose()?,
        })
    }
}

impl From<DeviceScreenshotOutput> for pb::ScreenshotDeviceResponse {
    fn from(value: DeviceScreenshotOutput) -> Self {
        pb::ScreenshotDeviceResponse {
            png: value.data.into(),
            name: value.name,
            width: value.width,
            height: value.height,
            scale: u32::from(value.scale),
        }
    }
}

impl TryFrom<pb::ScreenshotDeviceResponse> for DeviceScreenshotOutput {
    type Error = Invalid;

    fn try_from(value: pb::ScreenshotDeviceResponse) -> Result<Self, Invalid> {
        Ok(DeviceScreenshotOutput {
            mime_type: Png,
            data: value.png.into(),
            name: value.name,
            width: value.width,
            height: value.height,
            scale: narrow(value.scale, "a scale")?,
        })
    }
}

impl TryFrom<DeviceSnapshotInput> for pb::SnapshotDeviceRequest {
    type Error = Invalid;

    fn try_from(value: DeviceSnapshotInput) -> Result<Self, Invalid> {
        Ok(pb::SnapshotDeviceRequest {
            target: target(value.device, value.pane)?,
            source: number::<_, pb::SnapshotSource>(value.source),
        })
    }
}

impl TryFrom<pb::SnapshotDeviceRequest> for DeviceSnapshotInput {
    type Error = Invalid;

    fn try_from(value: pb::SnapshotDeviceRequest) -> Result<Self, Invalid> {
        let (device, pane) = target_fields(value.target);
        Ok(DeviceSnapshotInput {
            device,
            pane,
            source: chosen::<pb::SnapshotSource, _>(value.source, "what to read")?,
        })
    }
}

impl From<DeviceSnapshotOutput> for pb::SnapshotDeviceResponse {
    fn from(value: DeviceSnapshotOutput) -> Self {
        pb::SnapshotDeviceResponse {
            tree: value.tree,
            source: i32::from(pb::SnapshotSource::from(value.source)),
            elements: value.elements,
            truncated: value.truncated,
        }
    }
}

impl TryFrom<pb::SnapshotDeviceResponse> for DeviceSnapshotOutput {
    type Error = Invalid;

    fn try_from(value: pb::SnapshotDeviceResponse) -> Result<Self, Invalid> {
        Ok(DeviceSnapshotOutput {
            tree: value.tree,
            source: enumerated::<pb::SnapshotSource, _>(value.source, "what it was read from")?,
            elements: value.elements,
            truncated: value.truncated,
        })
    }
}

impl TryFrom<DeviceWaitInput> for pb::WaitForDeviceRequest {
    type Error = Invalid;

    fn try_from(value: DeviceWaitInput) -> Result<Self, Invalid> {
        Ok(pb::WaitForDeviceRequest {
            target: target(value.device, value.pane)?,
            quiet_ms: value.quiet_ms.unwrap_or_default(),
            timeout_ms: value.timeout_ms.unwrap_or_default(),
        })
    }
}

impl TryFrom<pb::WaitForDeviceRequest> for DeviceWaitInput {
    type Error = Invalid;

    fn try_from(value: pb::WaitForDeviceRequest) -> Result<Self, Invalid> {
        let (device, pane) = target_fields(value.target);
        Ok(DeviceWaitInput {
            device,
            pane,
            quiet_ms: given(value.quiet_ms),
            timeout_ms: given(value.timeout_ms),
        })
    }
}

impl From<DeviceWaitOutput> for pb::WaitForDeviceResponse {
    fn from(value: DeviceWaitOutput) -> Self {
        pb::WaitForDeviceResponse {
            still: value.still,
            took_ms: value.millis,
        }
    }
}

impl TryFrom<pb::WaitForDeviceResponse> for DeviceWaitOutput {
    type Error = Invalid;

    fn try_from(value: pb::WaitForDeviceResponse) -> Result<Self, Invalid> {
        Ok(DeviceWaitOutput {
            still: value.still,
            millis: value.took_ms,
        })
    }
}
