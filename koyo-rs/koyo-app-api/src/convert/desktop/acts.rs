//! Acting on the agent desktop: clicks, the pointer, drags, scrolls, typing and keys; and what
//! answers only that an act was done.

use koyo_proto::app::v1 as pb;
use koyo_rpc::call::{Invalid, required};
use koyo_rpc::said_as;

use crate::convert::records::{spot, spot_fields};
use crate::convert::{chosen, enumerated, enumeration, given, narrow, number};
use crate::ops::desktop::{
    DesktopClickInput, DesktopDone, DesktopDragInput, DesktopKeyInput, DesktopKeyOutput,
    DesktopMoveInput, DesktopScrollInput, DesktopSpot, DesktopTypeInput, Modifier,
};

enumeration!(Modifier => Modifier {
    Cmd => Command,
    Shift => Shift,
    Alt => Option,
    Ctrl => Control,
});

said_as!(
    DesktopDone {} in ClickOnDesktopResponse,
    MoveDesktopPointerResponse,
    DragOnDesktopResponse,
    ScrollOnDesktopResponse,
    TypeOnDesktopResponse,
    FocusDesktopWindowResponse,
    TakeDesktopFocusResponse,
    ReturnDesktopFocusResponse,
    CloseOnDesktopResponse,
);

/// Where an act lands, which it must say.
fn at(element: Option<String>, x: Option<f64>, y: Option<f64>) -> Result<pb::Spot, Invalid> {
    spot(element, x, y)?.ok_or_else(|| Invalid("give `ref`, or both `x` and `y`".to_owned()))
}

impl TryFrom<DesktopClickInput> for pb::ClickOnDesktopRequest {
    type Error = Invalid;

    fn try_from(value: DesktopClickInput) -> Result<Self, Invalid> {
        Ok(pb::ClickOnDesktopRequest {
            at: Some(at(value.element, value.x, value.y)?),
            window: value.window.unwrap_or_default(),
            button: number::<_, pb::MouseButton>(value.button),
            count: value.count.map_or(0, u32::from),
            modifiers: (value.modifiers.unwrap_or_default().into_iter())
                .map(|modifier| i32::from(pb::Modifier::from(modifier)))
                .collect(),
        })
    }
}

impl TryFrom<pb::ClickOnDesktopRequest> for DesktopClickInput {
    type Error = Invalid;

    fn try_from(value: pb::ClickOnDesktopRequest) -> Result<Self, Invalid> {
        let (element, x, y) = spot_fields(value.at);
        Ok(DesktopClickInput {
            element,
            x,
            y,
            window: given(value.window),
            button: chosen::<pb::MouseButton, _>(value.button, "a button")?,
            count: given(value.count)
                .map(|count| narrow(count, "a count"))
                .transpose()?,
            modifiers: given(
                (value.modifiers.into_iter())
                    .map(|modifier| enumerated::<pb::Modifier, _>(modifier, "a modifier"))
                    .collect::<Result<Vec<_>, _>>()?,
            ),
        })
    }
}

impl TryFrom<DesktopMoveInput> for pb::MoveDesktopPointerRequest {
    type Error = Invalid;

    fn try_from(value: DesktopMoveInput) -> Result<Self, Invalid> {
        Ok(pb::MoveDesktopPointerRequest {
            to: Some(at(value.element, value.x, value.y)?),
            window: value.window.unwrap_or_default(),
        })
    }
}

impl TryFrom<pb::MoveDesktopPointerRequest> for DesktopMoveInput {
    type Error = Invalid;

    fn try_from(value: pb::MoveDesktopPointerRequest) -> Result<Self, Invalid> {
        let (element, x, y) = spot_fields(value.to);
        Ok(DesktopMoveInput {
            element,
            x,
            y,
            window: given(value.window),
        })
    }
}

impl TryFrom<DesktopSpot> for pb::Spot {
    type Error = Invalid;

    fn try_from(value: DesktopSpot) -> Result<Self, Invalid> {
        at(value.element, value.x, value.y)
    }
}

impl From<pb::Spot> for DesktopSpot {
    fn from(value: pb::Spot) -> Self {
        let (element, x, y) = spot_fields(Some(value));
        DesktopSpot { element, x, y }
    }
}

impl TryFrom<DesktopDragInput> for pb::DragOnDesktopRequest {
    type Error = Invalid;

    fn try_from(value: DesktopDragInput) -> Result<Self, Invalid> {
        Ok(pb::DragOnDesktopRequest {
            from: Some(value.from.try_into()?),
            to: Some(value.to.try_into()?),
            window: value.window.unwrap_or_default(),
        })
    }
}

impl TryFrom<pb::DragOnDesktopRequest> for DesktopDragInput {
    type Error = Invalid;

    fn try_from(value: pb::DragOnDesktopRequest) -> Result<Self, Invalid> {
        Ok(DesktopDragInput {
            from: required(value.from, "where the drag starts")?.into(),
            to: required(value.to, "where the drag ends")?.into(),
            window: given(value.window),
        })
    }
}

impl TryFrom<DesktopScrollInput> for pb::ScrollOnDesktopRequest {
    type Error = Invalid;

    fn try_from(value: DesktopScrollInput) -> Result<Self, Invalid> {
        Ok(pb::ScrollOnDesktopRequest {
            at: Some(at(value.element, value.x, value.y)?),
            window: value.window.unwrap_or_default(),
            dx: value.dx.unwrap_or_default(),
            dy: value.dy.unwrap_or_default(),
        })
    }
}

impl TryFrom<pb::ScrollOnDesktopRequest> for DesktopScrollInput {
    type Error = Invalid;

    fn try_from(value: pb::ScrollOnDesktopRequest) -> Result<Self, Invalid> {
        let (element, x, y) = spot_fields(value.at);
        Ok(DesktopScrollInput {
            element,
            x,
            y,
            window: given(value.window),
            dx: given(value.dx),
            dy: given(value.dy),
        })
    }
}

impl TryFrom<DesktopTypeInput> for pb::TypeOnDesktopRequest {
    type Error = Invalid;

    fn try_from(value: DesktopTypeInput) -> Result<Self, Invalid> {
        use pb::type_on_desktop_request::Into as Field;
        let into = match (value.element, value.replace.unwrap_or_default()) {
            (None, true) => return Err(Invalid("`replace` needs the field's `ref`".to_owned())),
            (None, false) => None,
            (Some(element), false) => Some(Field::Element(element)),
            (Some(element), true) => Some(Field::ValueOf(element)),
        };
        Ok(pb::TypeOnDesktopRequest {
            text: value.text,
            into,
        })
    }
}

impl TryFrom<pb::TypeOnDesktopRequest> for DesktopTypeInput {
    type Error = Invalid;

    fn try_from(value: pb::TypeOnDesktopRequest) -> Result<Self, Invalid> {
        use pb::type_on_desktop_request::Into as Field;
        let (element, replace) = match value.into {
            None => (None, None),
            Some(Field::Element(element)) => (Some(element), None),
            Some(Field::ValueOf(element)) => (Some(element), Some(true)),
        };
        Ok(DesktopTypeInput {
            text: value.text,
            element,
            replace,
        })
    }
}

impl TryFrom<DesktopKeyInput> for pb::PressDesktopKeysRequest {
    type Error = Invalid;

    fn try_from(value: DesktopKeyInput) -> Result<Self, Invalid> {
        Ok(pb::PressDesktopKeysRequest {
            keys: value.keys,
            window: value.window.unwrap_or_default(),
        })
    }
}

impl TryFrom<pb::PressDesktopKeysRequest> for DesktopKeyInput {
    type Error = Invalid;

    fn try_from(value: pb::PressDesktopKeysRequest) -> Result<Self, Invalid> {
        Ok(DesktopKeyInput {
            keys: value.keys,
            window: given(value.window),
        })
    }
}

impl From<DesktopKeyOutput> for pb::PressDesktopKeysResponse {
    fn from(value: DesktopKeyOutput) -> Self {
        pb::PressDesktopKeysResponse {
            copied: value.copied.unwrap_or_default(),
        }
    }
}

impl TryFrom<pb::PressDesktopKeysResponse> for DesktopKeyOutput {
    type Error = Invalid;

    fn try_from(value: pb::PressDesktopKeysResponse) -> Result<Self, Invalid> {
        Ok(DesktopKeyOutput {
            copied: given(value.copied),
        })
    }
}
