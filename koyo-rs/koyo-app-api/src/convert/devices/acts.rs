//! Acting on a device's screen: touches, typing, keys, buttons, turning; and what each did.

use koyo_proto::app::v1 as pb;
use koyo_rpc::call::{Invalid, required};
use koyo_rpc::said_as;

use super::{target, target_fields};
use crate::convert::records::{spot, spot_fields};
use crate::convert::{enumerated, enumeration, given, narrow};
use crate::ops::device::{
    Change, DeviceActed, DeviceButtonInput, DeviceKeyInput, DevicePinchInput, DeviceRotateInput,
    DeviceScrollInput, DeviceSwipeInput, DeviceTapInput, DeviceTypeInput, Pressed,
};

enumeration!(Change { None, Small, Large });

enumeration!(Pressed => DeviceButton {
    Home => Home,
    Lock => Lock,
    VolumeUp => VolumeUp,
    VolumeDown => VolumeDown,
    AppSwitcher => AppSwitcher,
    ControlCenter => ControlCenter,
    NotificationCenter => NotificationCenter,
});

/// A duration the values hold in 32 bits, as the wire's milliseconds.
fn wide(ms: Option<u32>) -> u64 {
    ms.map_or(0, u64::from)
}

/// The wire's milliseconds as a duration the values hold in 32 bits, or none.
fn short(ms: u64, name: &str) -> Result<Option<u32>, Invalid> {
    given(ms)
        .map(|ms| u32::try_from(ms).map_err(|error| Invalid(format!("{name} is {ms}: {error}"))))
        .transpose()
}

/// A count the values hold in 8 bits, as the wire's, or none.
fn count(value: u32, name: &str) -> Result<Option<u8>, Invalid> {
    given(value).map(|value| narrow(value, name)).transpose()
}

impl From<DeviceActed> for pb::DeviceActed {
    fn from(value: DeviceActed) -> Self {
        pb::DeviceActed {
            name: value.name,
            change: i32::from(pb::Change::from(value.change)),
            region: value.region.map(Into::into),
            still: value.still,
            took_ms: value.millis,
            did: value.did,
        }
    }
}

impl TryFrom<pb::DeviceActed> for DeviceActed {
    type Error = Invalid;

    fn try_from(value: pb::DeviceActed) -> Result<Self, Invalid> {
        Ok(DeviceActed {
            name: value.name,
            change: enumerated::<pb::Change, _>(value.change, "how much changed")?,
            region: value.region.map(Into::into),
            still: value.still,
            millis: value.took_ms,
            did: value.did,
        })
    }
}

said_as!(
    DeviceActed => acted in TapDeviceResponse,
    SwipeDeviceResponse,
    ScrollDeviceResponse,
    PinchDeviceResponse,
    TypeOnDeviceResponse,
    PressDeviceKeysResponse,
    PressDeviceButtonResponse,
    RotateDeviceResponse,
);

impl TryFrom<DeviceTapInput> for pb::TapDeviceRequest {
    type Error = Invalid;

    fn try_from(value: DeviceTapInput) -> Result<Self, Invalid> {
        let at = spot(value.r#ref, value.x, value.y)?
            .ok_or_else(|| Invalid("give `ref`, or both `x` and `y`".to_owned()))?;
        Ok(pb::TapDeviceRequest {
            target: target(value.device, value.pane)?,
            at: Some(at),
            count: value.count.map_or(0, u32::from),
            hold_ms: wide(value.hold_ms),
            fingers: value.fingers.map_or(0, u32::from),
        })
    }
}

impl TryFrom<pb::TapDeviceRequest> for DeviceTapInput {
    type Error = Invalid;

    fn try_from(value: pb::TapDeviceRequest) -> Result<Self, Invalid> {
        let (device, pane) = target_fields(value.target);
        let (r#ref, x, y) = spot_fields(value.at);
        Ok(DeviceTapInput {
            device,
            pane,
            r#ref,
            x,
            y,
            count: count(value.count, "taps")?,
            hold_ms: short(value.hold_ms, "a hold")?,
            fingers: count(value.fingers, "fingers")?,
        })
    }
}

impl TryFrom<DeviceSwipeInput> for pb::SwipeDeviceRequest {
    type Error = Invalid;

    fn try_from(value: DeviceSwipeInput) -> Result<Self, Invalid> {
        let from = spot(value.r#ref, value.x, value.y)?
            .ok_or_else(|| Invalid("give where it begins: `ref`, or `x` and `y`".to_owned()))?;
        let (Some(x), Some(y)) = (value.to_x, value.to_y) else {
            return Err(Invalid("give where it ends: `toX` and `toY`".to_owned()));
        };
        Ok(pb::SwipeDeviceRequest {
            target: target(value.device, value.pane)?,
            from: Some(from),
            to: Some(pb::Point { x, y }),
            duration_ms: wide(value.ms),
            fingers: value.fingers.map_or(0, u32::from),
        })
    }
}

impl TryFrom<pb::SwipeDeviceRequest> for DeviceSwipeInput {
    type Error = Invalid;

    fn try_from(value: pb::SwipeDeviceRequest) -> Result<Self, Invalid> {
        let (device, pane) = target_fields(value.target);
        let (r#ref, x, y) = spot_fields(value.from);
        let to = required(value.to, "where the swipe ends")?;
        Ok(DeviceSwipeInput {
            device,
            pane,
            r#ref,
            x,
            y,
            to_x: Some(to.x),
            to_y: Some(to.y),
            ms: short(value.duration_ms, "a swipe's length")?,
            fingers: count(value.fingers, "fingers")?,
        })
    }
}

impl TryFrom<DeviceScrollInput> for pb::ScrollDeviceRequest {
    type Error = Invalid;

    fn try_from(value: DeviceScrollInput) -> Result<Self, Invalid> {
        Ok(pb::ScrollDeviceRequest {
            target: target(value.device, value.pane)?,
            at: spot(value.r#ref, value.x, value.y)?,
            dx: value.dx.unwrap_or_default(),
            dy: value.dy.unwrap_or_default(),
        })
    }
}

impl TryFrom<pb::ScrollDeviceRequest> for DeviceScrollInput {
    type Error = Invalid;

    fn try_from(value: pb::ScrollDeviceRequest) -> Result<Self, Invalid> {
        let (device, pane) = target_fields(value.target);
        let (r#ref, x, y) = spot_fields(value.at);
        Ok(DeviceScrollInput {
            device,
            pane,
            r#ref,
            x,
            y,
            dx: given(value.dx),
            dy: given(value.dy),
        })
    }
}

impl TryFrom<DevicePinchInput> for pb::PinchDeviceRequest {
    type Error = Invalid;

    fn try_from(value: DevicePinchInput) -> Result<Self, Invalid> {
        Ok(pb::PinchDeviceRequest {
            target: target(value.device, value.pane)?,
            at: spot(value.r#ref, value.x, value.y)?,
            scale: value.scale.unwrap_or_default(),
            degrees: value.degrees.unwrap_or_default(),
            duration_ms: wide(value.ms),
        })
    }
}

impl TryFrom<pb::PinchDeviceRequest> for DevicePinchInput {
    type Error = Invalid;

    fn try_from(value: pb::PinchDeviceRequest) -> Result<Self, Invalid> {
        let (device, pane) = target_fields(value.target);
        let (r#ref, x, y) = spot_fields(value.at);
        Ok(DevicePinchInput {
            device,
            pane,
            r#ref,
            x,
            y,
            scale: given(value.scale),
            degrees: given(value.degrees),
            ms: short(value.duration_ms, "a pinch's length")?,
        })
    }
}

impl TryFrom<DeviceTypeInput> for pb::TypeOnDeviceRequest {
    type Error = Invalid;

    fn try_from(value: DeviceTypeInput) -> Result<Self, Invalid> {
        Ok(pb::TypeOnDeviceRequest {
            target: target(value.device, value.pane)?,
            text: value.text,
            into: value.into.unwrap_or_default(),
        })
    }
}

impl TryFrom<pb::TypeOnDeviceRequest> for DeviceTypeInput {
    type Error = Invalid;

    fn try_from(value: pb::TypeOnDeviceRequest) -> Result<Self, Invalid> {
        let (device, pane) = target_fields(value.target);
        Ok(DeviceTypeInput {
            device,
            pane,
            text: value.text,
            into: given(value.into),
        })
    }
}

impl TryFrom<DeviceKeyInput> for pb::PressDeviceKeysRequest {
    type Error = Invalid;

    fn try_from(value: DeviceKeyInput) -> Result<Self, Invalid> {
        Ok(pb::PressDeviceKeysRequest {
            target: target(value.device, value.pane)?,
            combo: value.combo,
        })
    }
}

impl TryFrom<pb::PressDeviceKeysRequest> for DeviceKeyInput {
    type Error = Invalid;

    fn try_from(value: pb::PressDeviceKeysRequest) -> Result<Self, Invalid> {
        let (device, pane) = target_fields(value.target);
        Ok(DeviceKeyInput {
            device,
            pane,
            combo: value.combo,
        })
    }
}

impl TryFrom<DeviceButtonInput> for pb::PressDeviceButtonRequest {
    type Error = Invalid;

    fn try_from(value: DeviceButtonInput) -> Result<Self, Invalid> {
        Ok(pb::PressDeviceButtonRequest {
            target: target(value.device, value.pane)?,
            button: i32::from(pb::DeviceButton::from(value.button)),
        })
    }
}

impl TryFrom<pb::PressDeviceButtonRequest> for DeviceButtonInput {
    type Error = Invalid;

    fn try_from(value: pb::PressDeviceButtonRequest) -> Result<Self, Invalid> {
        let (device, pane) = target_fields(value.target);
        Ok(DeviceButtonInput {
            device,
            pane,
            button: enumerated::<pb::DeviceButton, _>(value.button, "the button")?,
        })
    }
}

impl TryFrom<DeviceRotateInput> for pb::RotateDeviceRequest {
    type Error = Invalid;

    fn try_from(value: DeviceRotateInput) -> Result<Self, Invalid> {
        Ok(pb::RotateDeviceRequest {
            target: target(value.device, value.pane)?,
            to: i32::from(pb::Facing::from(value.to)),
        })
    }
}

impl TryFrom<pb::RotateDeviceRequest> for DeviceRotateInput {
    type Error = Invalid;

    fn try_from(value: pb::RotateDeviceRequest) -> Result<Self, Invalid> {
        let (device, pane) = target_fields(value.target);
        Ok(DeviceRotateInput {
            device,
            pane,
            to: enumerated::<pb::Facing, _>(value.to, "which way to face")?,
        })
    }
}
