//! What a page last looked like, shown in its place as it comes back into sight until a frame
//! of it is on screen, under its view as that fades in (`docs/native-pages.md` 5).
//!
//! The engine keeps the last frames of only a few pages out of sight, and lets the rest go, so
//! a page shown again after a while has nothing of itself to show until its next frame is on
//! screen. The engine shows the page's view only from then, fading it in over the settings'
//! `focus_fade_ms` (`AppRequest::FadeIn`), and the app draws the page's picture in its place
//! until that's done: under the view, in the window's own drawing, at the page's corners, and
//! blurred by the renderer (`set_surface_blur`) by the settings' `focus_blur_pt`. However long
//! the page takes, its place shows the picture, never a blank: the picture goes only once the
//! page has said a frame of it is on screen (`HostEvent::Presented`) and its view has faded in
//! over it. As the view fades in, the picture under it comes sharp over the same length, easing
//! out as the fade does (`theme::into_focus`), so the page comes in from blurred to sharp and
//! not only from transparent. A page with no picture yet shows the island's card there, until
//! its view has faded in, whatever colour it says its canvas is meanwhile.
//!
//! A page comes back as the person sees it again after the engine had it hidden: its tab shown
//! again, its window uncovered or brought back from another space, a notice over it taken
//! away ([`BrowserView::follow_sight`], which the page's sight calls as it changes). A page an
//! agent kept awake meanwhile never stopped being on screen, and comes back as it is.
//!
//! The picture is taken while the page is in sight, so taking it changes nothing the page sees:
//! [`SETTLE`] after it comes into sight, loads, is scrolled or changes its address or title. The
//! engine's picture is the page's whole size; it's made [`WIDEST`] across and kept as a JPEG, in
//! memory only, never on disk, and let go of with the page.

use std::io::Cursor;
use std::sync::Arc;
use std::time::{Duration, Instant};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use gpui_kit::{App, Bounds, Context, Pixels, RenderImage, Task, Window};
use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;
use image::{ImageFormat, Rgba};
use objc2_core_foundation::CFRetained;
use objc2_core_video::CVPixelBuffer;

use super::view::BrowserView;
use crate::settings;
use crate::surfaces::marker;
use crate::theme::{card::INSIDE_RADIUS, into_focus};

/// How long after the page came into sight, loaded, was scrolled or changed its picture is
/// taken, so it shows the page settled.
const SETTLE: Duration = Duration::from_millis(1200);

/// How long an app-owned pane waits before capturing another stand-in picture, so rapid
/// switches between Chat and Editor do not stall Chromium with repeated screenshots.
const OWN_COOLDOWN: Duration = Duration::from_secs(30);

/// How wide a kept picture is, in pixels.
const WIDEST: u32 = 720;

/// How much of the picture's detail its JPEG keeps.
const QUALITY: u8 = 80;

/// A page coming back into sight: its picture in its place, if it has one.
struct Reveal {
    image: Option<Arc<RenderImage>>,
    /// From the page saying a frame of it is on screen: when its view began fading in over the
    /// picture, which comes sharp meanwhile, and what lets the picture go once it has.
    fading: Option<(Instant, Task<()>)>,
}

/// A page's picture, and its showing in the page's place as it comes back.
#[derive(Default)]
pub struct StandIn {
    /// The page's picture, a JPEG.
    picture: Option<Box<[u8]>>,
    reveal: Option<Reveal>,
    /// The buffer that stands for the picture's blur (`set_surface_blur`), made the first time
    /// the picture is shown; none where there can't be one, and the picture shows sharp.
    blur: Option<CFRetained<CVPixelBuffer>>,
    /// The next picture's taking, once it's due.
    taking: Option<Task<()>>,
    /// When the last picture was captured.
    captured_at: Option<Instant>,
    /// Whether the person sees the page, as its sight last said.
    in_sight: bool,
    /// Whether the engine has the page on screen, as its sight last said.
    on_screen: bool,
}

impl BrowserView {
    /// Follows the page's sight as it changes: the page's picture goes in its place as the person
    /// sees it again after the engine had it hidden, and its next picture is due as it comes into
    /// sight. Out of sight no picture is due, and the one in its place goes once the engine has
    /// the page hidden: until then its view is as it was, still to show or fading in, and a page
    /// seen again that soon has its picture under it still.
    pub(super) fn follow_sight(&mut self, cx: &mut Context<Self>) {
        let (in_sight, on_screen) = (self.drawn(), self.on_screen());
        let was = std::mem::replace(&mut self.stand_in.in_sight, in_sight);
        let hidden = !std::mem::replace(&mut self.stand_in.on_screen, on_screen);
        if in_sight && !was {
            if hidden {
                self.cover(cx);
            }
            self.picture_due(cx);
        }
        if !in_sight {
            self.stand_in.taking = None;
        }
        if !on_screen {
            self.uncover(cx);
        }
    }

    /// The page is coming back: its picture goes in its place, if it has one, until a frame of
    /// the page is on screen and its view has faded in over it.
    fn cover(&mut self, cx: &mut App) {
        let image = (self.stand_in.picture.as_deref()).and_then(|picture| {
            decode(picture)
                .inspect_err(|why| log::warn!("a page's picture didn't decode: {why}"))
                .ok()
        });
        self.uncover(cx);
        if image.is_some() && self.stand_in.blur.is_none() {
            self.stand_in.blur = marker();
        }
        self.stand_in.reveal = Some(Reveal { image, fading: None });
    }

    /// The page has come back, or is out of sight: its picture is taken out of its place, and
    /// out of the GPU's atlas of every window, where each showing of it is a copy of its own,
    /// once whatever's being drawn now is done: a window being drawn isn't in the app's list of
    /// windows until then.
    fn uncover(&mut self, cx: &mut App) {
        if let Some(Reveal { image: Some(image), .. }) = self.stand_in.reveal.take() {
            cx.defer(move |cx| cx.drop_image(image, None));
        }
    }

    /// Whether the page is coming back: shown again to the engine, its view still to show or
    /// fading in. What's behind it then is its picture or, with none, the island's card, and
    /// not its canvas (`page.rs`): a page opened that names no background said its canvas
    /// white while its view was still fading in, and the white showed through it, 14 to 20
    /// parts in a hundred for two frames, recorded on the owner's screen (2026-12-06).
    pub(super) fn coming_back(&self) -> bool {
        self.stand_in.reveal.is_some()
    }

    /// A frame of the page is on screen since it came back into sight: its view fades in over
    /// the settings' `focus_fade_ms` as its picture comes sharp, and the picture goes once it has.
    pub(super) fn presented(&mut self, cx: &mut Context<Self>) {
        let Some(reveal) = &mut self.stand_in.reveal else {
            return;
        };
        let length = settings::get(cx).focus_fade();
        let began = cx.background_executor().now();
        let gone = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(length).await;
            let _ = this.update(cx, |view, cx| {
                view.uncover(cx);
                cx.notify();
            });
        });
        reveal.fading = Some((began, gone));
        cx.notify();
    }

    /// Paints the page's picture in its place `bounds`, under its view, at its corners and
    /// blurred by the settings' `focus_blur_pt`, while it comes back, the blur easing to none as
    /// the view fades in over it, a frame asked for at each step; nothing once it's gone.
    pub(super) fn paint_stand_in(&self, bounds: Bounds<Pixels>, window: &mut Window, cx: &App) {
        let Some(reveal) = &self.stand_in.reveal else {
            return;
        };
        let Some(image) = &reveal.image else {
            return;
        };
        let radii = self.corner_radii();
        if let Err(why) = window.paint_image(bounds, bounds, radii, image.clone(), 0, false) {
            log::warn!("a page's picture didn't paint: {why}");
        }
        let Some(buffer) = &self.stand_in.blur else {
            return;
        };
        let left = reveal.fading.as_ref().map_or(1., |(began, _)| {
            let since = cx.background_executor().now().saturating_duration_since(*began);
            into_focus::left_after(since, settings::get(cx).focus_fade())
        });
        if reveal.fading.is_some() && left > 0. {
            window.request_animation_frame();
        }
        let round = self.rounded;
        let all = round.top_left && round.top_right && round.bottom_left && round.bottom_right;
        let corner = if all { INSIDE_RADIUS } else { 0. };
        into_focus::paint(bounds, buffer, left, corner, window, cx);
    }

    /// Takes the page's picture [`SETTLE`] from now, while it's in sight, unless one is due
    /// sooner: a page that keeps changing (a title that counts, a scroll) still has one taken.
    pub(super) fn picture_due(&mut self, cx: &mut Context<Self>) {
        if !self.stand_in.in_sight || self.stand_in.taking.is_some() {
            return;
        }
        if !self.browses()
            && let Some(at) = self.stand_in.captured_at
            && cx.background_executor().now().saturating_duration_since(at) < OWN_COOLDOWN
        {
            return;
        }
        self.stand_in.taking = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SETTLE).await;
            let _ = this.update(cx, |view, cx| {
                view.stand_in.taking = None;
                view.take_picture(cx);
            });
        }));
    }

    /// Asks the engine for the page's picture, made smaller off the main thread. A
    /// page loading has its picture taken once its load ends, which asks for one; a page in
    /// responsive mode, which is shown no picture, has none taken.
    fn take_picture(&mut self, cx: &mut Context<Self>) {
        if self.page.loading || self.responsive.mode.is_some() || !self.is_open(cx) {
            return;
        }
        self.stand_in.captured_at = Some(cx.background_executor().now());
        let asked = self.browsers.update(cx, |browsers, _| {
            browsers.call(self.pane, "Page.captureScreenshot", serde_json::json!({
                "format": "jpeg",
                "quality": 70,
                "optimizeForSpeed": true,
            }))
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(serde_json::Value::Object(mut answer))) = asked.await else {
                return;
            };
            let Some(serde_json::Value::String(data)) = answer.remove("data") else {
                return;
            };
            let made = cx.background_executor().spawn(async move { shrink(&data) }).await;
            let _ = this.update(cx, |view, _| match made {
                Ok(jpeg) => view.stand_in.picture = Some(jpeg),
                Err(why) => log::warn!("a page's picture wasn't kept: {why}"),
            });
        })
        .detach();
    }
}

/// The engine's picture, base64 of a JPEG of the page's whole size, made [`WIDEST`] across and
/// kept as a JPEG.
fn shrink(base64: &str) -> Result<Box<[u8]>, String> {
    let bytes = STANDARD.decode(base64).map_err(|why| why.to_string())?;
    let image = image::load_from_memory_with_format(&bytes, ImageFormat::Jpeg).map_err(|why| why.to_string())?;
    let height = (u64::from(image.height()) * u64::from(WIDEST) / u64::from(image.width().max(1))).max(1);
    let small = image
        .resize_exact(WIDEST, u32::try_from(height).unwrap_or(1), FilterType::Triangle)
        .into_rgb8();
    let mut jpeg = Vec::new();
    JpegEncoder::new_with_quality(&mut Cursor::new(&mut jpeg), QUALITY)
        .encode_image(&small)
        .map_err(|why| why.to_string())?;
    Ok(jpeg.into_boxed_slice())
}

/// A kept picture as GPUI paints it: its pixels in the order GPUI's renderer takes, blue first.
fn decode(jpeg: &[u8]) -> Result<Arc<RenderImage>, String> {
    let image = image::load_from_memory_with_format(jpeg, ImageFormat::Jpeg).map_err(|why| why.to_string())?;
    let mut pixels = image.into_rgba8();
    for Rgba(pixel) in pixels.pixels_mut() {
        pixel.swap(0, 2);
    }
    Ok(Arc::new(RenderImage::new(vec![image::Frame::new(pixels)])))
}

#[cfg(test)]
mod tests {
    use super::{WIDEST, decode, shrink};
    use base64::Engine as _;
    use base64::engine::general_purpose::STANDARD;

    /// The engine's whole-size picture is kept `WIDEST` across, its shape kept, and decodes as
    /// GPUI paints it.
    #[test]
    fn a_page_picture_is_kept_smaller_and_decodes() {
        let page = image::RgbImage::from_fn(2688, 2004, |x, _| {
            if x < 1344 { image::Rgb([0, 0, 0]) } else { image::Rgb([255, 255, 255]) }
        });
        let mut jpeg = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut std::io::Cursor::new(&mut jpeg), 70)
            .encode_image(&page)
            .unwrap();
        let kept = shrink(&STANDARD.encode(&jpeg)).unwrap();
        let read = image::load_from_memory(&kept).unwrap().to_rgb8();
        assert_eq!((read.width(), read.height()), (WIDEST, 536));
        let size = decode(&kept).unwrap().size(0);
        assert_eq!((size.width.0, size.height.0), (720, 536));
    }
}
