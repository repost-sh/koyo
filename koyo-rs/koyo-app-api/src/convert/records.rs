//! What several services share (`records.proto`): scopes and refusals' codes, where a pane is and
//! what it shows, points, spots and boxes, mouse buttons, who drives something, a page's size
//! and orientation, and a page's question.

use koyo_proto::app::v1 as pb;
use koyo_rpc::call::{Invalid, required};

use crate::convert::{chosen, enumerated, enumeration, given};
use crate::ops::browser::{DeviceName, DialogKind, MouseButton, Orientation, PageDialog};
use crate::ops::device::Region;
use crate::ops::shared::{Controller, OpenKind, PaneKind, PanePlace};
use crate::{ErrorCode, Scope};

enumeration!(Scope {
    Read,
    Navigate,
    Manage,
    Browser,
    Desktop,
    Devices,
    Settings,
    Destructive,
});

enumeration!(ErrorCode {
    InvalidInput,
    NotFound,
    Ambiguous,
    ScopeDenied,
    UserDeclined,
    RequestConflict,
    ControlDisabled,
    ChatAtWork,
    PersonHasControl,
    ControlRequired,
    ConsentRequired,
    Timeout,
    BrowserUnavailable,
    DesktopUnavailable,
    DeviceUnavailable,
    DeviceNeedsPerson,
    GitFailed,
    Internal,
    TerminalNotFound,
    Unsupported,
});

enumeration!(PaneKind {
    Terminal,
    Browser,
    Editor,
    Viewer,
    Chat,
    Desktop,
    Device,
    Launcher,
});

impl From<OpenKind> for pb::PaneKind {
    fn from(value: OpenKind) -> Self {
        match value {
            OpenKind::Terminal => pb::PaneKind::Terminal,
            OpenKind::Browser => pb::PaneKind::Browser,
            OpenKind::Editor => pb::PaneKind::Editor,
            OpenKind::Chat => pb::PaneKind::Chat,
            OpenKind::Desktop => pb::PaneKind::Desktop,
            OpenKind::Device => pb::PaneKind::Device,
            OpenKind::Launcher => pb::PaneKind::Launcher,
        }
    }
}

enumeration!(MouseButton {
    Left,
    Middle,
    Right,
});

enumeration!(Orientation {
    Portrait,
    Landscape,
});

enumeration!(DialogKind {
    Alert,
    Confirm,
    Prompt,
    Leave,
    SignIn,
    Permission,
    Certificate,
    FileChooser,
});

impl From<PanePlace> for pb::PanePlace {
    fn from(value: PanePlace) -> Self {
        pb::PanePlace {
            pane: value.pane,
            tab: value.tab,
            worktree: value.worktree,
        }
    }
}

impl From<pb::PanePlace> for PanePlace {
    fn from(value: pb::PanePlace) -> Self {
        PanePlace {
            pane: value.pane,
            tab: value.tab,
            worktree: value.worktree,
        }
    }
}

/// Where a pane is, as a response carries it.
pub(crate) fn place(value: Option<pb::PanePlace>) -> Result<PanePlace, Invalid> {
    Ok(required(value, "where the pane is")?.into())
}

/// `element` or the point `x`, `y`, one or neither, as a spot: anything else is [`Invalid`].
pub(crate) fn spot(
    element: Option<String>,
    x: Option<f64>,
    y: Option<f64>,
) -> Result<Option<pb::Spot>, Invalid> {
    let at = match (element, x, y) {
        (None, None, None) => return Ok(None),
        (Some(element), None, None) => pb::spot::At::Element(element),
        (None, Some(x), Some(y)) => pb::spot::At::Point(pb::Point { x, y }),
        (Some(_), _, _) => return Err(Invalid("give `ref` or `x` and `y`, not both".to_owned())),
        _ => return Err(Invalid("a point needs both `x` and `y`".to_owned())),
    };
    Ok(Some(pb::Spot { at: Some(at) }))
}

/// A spot's element or point, as the values' `ref`, `x` and `y`.
pub(crate) fn spot_fields(spot: Option<pb::Spot>) -> (Option<String>, Option<f64>, Option<f64>) {
    match spot.and_then(|spot| spot.at) {
        None => (None, None, None),
        Some(pb::spot::At::Element(element)) => (Some(element), None, None),
        Some(pb::spot::At::Point(point)) => (None, Some(point.x), Some(point.y)),
    }
}

impl From<Region> for pb::Region {
    fn from(value: Region) -> Self {
        pb::Region {
            x: value.x,
            y: value.y,
            width: value.width,
            height: value.height,
        }
    }
}

impl From<pb::Region> for Region {
    fn from(value: pb::Region) -> Self {
        Region {
            x: value.x,
            y: value.y,
            width: value.width,
            height: value.height,
        }
    }
}

impl From<Controller> for pb::Controller {
    fn from(value: Controller) -> Self {
        pb::Controller {
            who: Some(match value {
                Controller::Agent(name) => pb::controller::Who::Agent(name),
                Controller::Person => pb::controller::Who::Person(pb::Person {}),
            }),
        }
    }
}

impl TryFrom<pb::Controller> for Controller {
    type Error = Invalid;

    fn try_from(value: pb::Controller) -> Result<Self, Invalid> {
        Ok(match required(value.who, "who drives it")? {
            pb::controller::Who::Agent(name) => Controller::Agent(name),
            pb::controller::Who::Person(pb::Person {}) => Controller::Person,
        })
    }
}

/// A device preset as the wire names it: the domain's `responsive` is a size of its own, no
/// device's, which is [`Invalid`] here.
pub(crate) fn device_name(value: DeviceName) -> Result<pb::DeviceName, Invalid> {
    Ok(match value {
        DeviceName::Responsive => {
            return Err(Invalid(
                "`responsive` is a size of its own, not a device".to_owned(),
            ));
        }
        DeviceName::IphoneSe => pb::DeviceName::IphoneSe,
        DeviceName::Iphone15 => pb::DeviceName::Iphone15,
        DeviceName::Iphone15ProMax => pb::DeviceName::Iphone15ProMax,
        DeviceName::Pixel8 => pb::DeviceName::Pixel8,
        DeviceName::GalaxyS24 => pb::DeviceName::GalaxyS24,
        DeviceName::IpadMini => pb::DeviceName::IpadMini,
        DeviceName::IpadPro11 => pb::DeviceName::IpadPro11,
    })
}

impl TryFrom<pb::DeviceName> for DeviceName {
    type Error = Invalid;

    fn try_from(value: pb::DeviceName) -> Result<Self, Invalid> {
        Ok(match value {
            pb::DeviceName::Unspecified => return Err(Invalid("it names no device".to_owned())),
            pb::DeviceName::IphoneSe => DeviceName::IphoneSe,
            pb::DeviceName::Iphone15 => DeviceName::Iphone15,
            pb::DeviceName::Iphone15ProMax => DeviceName::Iphone15ProMax,
            pb::DeviceName::Pixel8 => DeviceName::Pixel8,
            pb::DeviceName::GalaxyS24 => DeviceName::GalaxyS24,
            pb::DeviceName::IpadMini => DeviceName::IpadMini,
            pb::DeviceName::IpadPro11 => DeviceName::IpadPro11,
        })
    }
}

/// A device preset's number on the wire.
pub(crate) fn device_number(value: DeviceName) -> Result<i32, Invalid> {
    device_name(value).map(i32::from)
}

/// The orientation the wire's `value` names, or none.
pub(crate) fn orientation(value: i32) -> Result<Option<Orientation>, Invalid> {
    chosen::<pb::Orientation, Orientation>(value, "an orientation")
}

impl From<PageDialog> for pb::PageDialog {
    fn from(value: PageDialog) -> Self {
        pb::PageDialog {
            kind: i32::from(pb::DialogKind::from(value.kind)),
            message: value.message,
            default_text: value.default_text.unwrap_or_default(),
        }
    }
}

impl TryFrom<pb::PageDialog> for PageDialog {
    type Error = Invalid;

    fn try_from(value: pb::PageDialog) -> Result<Self, Invalid> {
        Ok(PageDialog {
            kind: enumerated::<pb::DialogKind, _>(value.kind, "a dialog's kind")?,
            message: value.message,
            default_text: given(value.default_text),
        })
    }
}
