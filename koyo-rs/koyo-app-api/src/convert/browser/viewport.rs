//! A page's size: the viewport it's laid out at, and a change of it.

use koyo_proto::app::v1 as pb;
use koyo_rpc::call::{Invalid, required};

use crate::convert::records::{device_number, orientation};
use crate::convert::{enumerated, given};
use crate::ops::browser::{
    BrowserViewportInput, BrowserViewportOutput, DeviceName, FitWord, Viewport, ViewportMode,
    ViewportZoom,
};
use crate::ops::image::PngImage;

impl From<ViewportZoom> for pb::Zoom {
    fn from(value: ViewportZoom) -> Self {
        pb::Zoom {
            zoom: Some(match value {
                ViewportZoom::Fit(FitWord::Fit) => pb::zoom::Zoom::Fit(pb::Fit {}),
                ViewportZoom::Percent(percent) => pb::zoom::Zoom::Percent(percent),
            }),
        }
    }
}

impl TryFrom<pb::Zoom> for ViewportZoom {
    type Error = Invalid;

    fn try_from(value: pb::Zoom) -> Result<Self, Invalid> {
        Ok(match required(value.zoom, "how large it shows")? {
            pb::zoom::Zoom::Fit(pb::Fit {}) => ViewportZoom::Fit(FitWord::Fit),
            pb::zoom::Zoom::Percent(percent) => ViewportZoom::Percent(percent),
        })
    }
}

impl From<Viewport> for pb::Viewport {
    fn from(value: Viewport) -> Self {
        use pb::page_size::Size;
        let size = match (value.mode, value.device.map(device_number)) {
            (ViewportMode::Fill, _) => Size::Fill(pb::Fill {}),
            (ViewportMode::Device, Some(Ok(device))) => Size::Device(device),
            _ => Size::Free(pb::FreeSize {
                width: value.width,
                height: value.height,
            }),
        };
        pb::Viewport {
            size: Some(pb::PageSize { size: Some(size) }),
            orientation: i32::from(pb::Orientation::from(value.orientation)),
            width: value.width,
            height: value.height,
            scale: value.scale,
            mobile: value.mobile,
            touch: value.touch,
            user_agent: value.user_agent.unwrap_or_default(),
            zoom: Some(value.zoom.into()),
            shown_percent: value.shown_percent,
            set_by: value.set_by.map(Into::into),
        }
    }
}

impl TryFrom<pb::Viewport> for Viewport {
    type Error = Invalid;

    fn try_from(value: pb::Viewport) -> Result<Self, Invalid> {
        use pb::page_size::Size;
        let size = required(
            required(value.size, "the page's size")?.size,
            "the page's size",
        )?;
        let (mode, device) = match size {
            Size::Fill(pb::Fill {}) => (ViewportMode::Fill, None),
            Size::Device(device) => (
                ViewportMode::Device,
                Some(enumerated::<pb::DeviceName, DeviceName>(
                    device, "a device",
                )?),
            ),
            Size::Free(_) => (ViewportMode::Responsive, None),
        };
        Ok(Viewport {
            mode,
            device,
            width: value.width,
            height: value.height,
            scale: value.scale,
            mobile: value.mobile,
            touch: value.touch,
            user_agent: given(value.user_agent),
            orientation: enumerated::<pb::Orientation, _>(value.orientation, "an orientation")?,
            zoom: required(value.zoom, "how large it shows")?.try_into()?,
            shown_percent: value.shown_percent,
            set_by: value.set_by.map(TryInto::try_into).transpose()?,
        })
    }
}

impl TryFrom<BrowserViewportInput> for pb::SetPageViewportRequest {
    type Error = Invalid;

    fn try_from(value: BrowserViewportInput) -> Result<Self, Invalid> {
        use pb::page_size::Size;
        let free = value.width.is_some() || value.height.is_some();
        let free_size = || {
            Size::Free(pb::FreeSize {
                width: value.width.unwrap_or_default(),
                height: value.height.unwrap_or_default(),
            })
        };
        let size = match (value.fill.unwrap_or_default(), value.device) {
            (true, None) => {
                let more = free
                    || value.scale.is_some()
                    || value.mobile.is_some()
                    || value.touch.is_some()
                    || value.user_agent.is_some()
                    || value.orientation.is_some()
                    || value.zoom.is_some();
                if more {
                    return Err(Invalid("`fill` takes nothing else".to_owned()));
                }
                Some(Size::Fill(pb::Fill {}))
            }
            (true, Some(_)) => return Err(Invalid("`fill` takes nothing else".to_owned())),
            (false, Some(DeviceName::Responsive)) => Some(free_size()),
            (false, Some(_)) if free => {
                return Err(Invalid("give a device or a size, not both".to_owned()));
            }
            (false, Some(device)) => Some(Size::Device(device_number(device)?)),
            (false, None) => free.then(free_size),
        };
        Ok(pb::SetPageViewportRequest {
            pane: value.pane.unwrap_or_default(),
            size: size.map(|size| pb::PageSize { size: Some(size) }),
            orientation: value
                .orientation
                .map_or(0, |it| i32::from(pb::Orientation::from(it))),
            zoom: value.zoom.map(Into::into),
            scale: value.scale,
            mobile: value.mobile,
            touch: value.touch,
            user_agent: value.user_agent,
            screenshot: value.screenshot.unwrap_or_default(),
        })
    }
}

impl TryFrom<pb::SetPageViewportRequest> for BrowserViewportInput {
    type Error = Invalid;

    fn try_from(value: pb::SetPageViewportRequest) -> Result<Self, Invalid> {
        use pb::page_size::Size;
        let mut input = BrowserViewportInput {
            pane: given(value.pane),
            device: None,
            width: None,
            height: None,
            scale: value.scale,
            mobile: value.mobile,
            touch: value.touch,
            user_agent: value.user_agent,
            orientation: orientation(value.orientation)?,
            zoom: value.zoom.map(TryInto::try_into).transpose()?,
            fill: None,
            screenshot: given(value.screenshot),
        };
        match value
            .size
            .map(|size| required(size.size, "the page's size"))
            .transpose()?
        {
            None => {}
            Some(Size::Fill(pb::Fill {})) => input.fill = Some(true),
            Some(Size::Device(device)) => {
                input.device = Some(enumerated::<pb::DeviceName, _>(device, "a device")?);
            }
            Some(Size::Free(free)) => {
                input.device = Some(DeviceName::Responsive);
                input.width = given(free.width);
                input.height = given(free.height);
            }
        }
        Ok(input)
    }
}

impl From<BrowserViewportOutput> for pb::SetPageViewportResponse {
    fn from(value: BrowserViewportOutput) -> Self {
        pb::SetPageViewportResponse {
            viewport: Some(value.viewport.into()),
            settled: value.settled,
            png: value
                .screenshot
                .map(|image| image.data.into())
                .unwrap_or_default(),
        }
    }
}

impl TryFrom<pb::SetPageViewportResponse> for BrowserViewportOutput {
    type Error = Invalid;

    fn try_from(value: pb::SetPageViewportResponse) -> Result<Self, Invalid> {
        Ok(BrowserViewportOutput {
            viewport: required(value.viewport, "the page's viewport")?.try_into()?,
            settled: value.settled,
            screenshot: given(value.png).map(|png| PngImage::new(png.into())),
        })
    }
}
