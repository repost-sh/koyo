//! What a page last looked like, blurred, shown over it as it comes back into sight until it
//! has drawn again, then faded away (`docs/native-pages.md` 5).
//!
//! The engine keeps the last frames of only a few pages out of sight, and lets the rest go, so
//! a page shown again after a while shows only its background until its next frame. Over that
//! gap the app shows the page's picture, blurred, in the page's place and at its corners, and
//! once the page says it drew (`HostEvent::Drawn`) fades it out over [`FADE`], easing out: the
//! page as it was, softened, comes into focus as the page as it is.
//!
//! A page comes back as the person sees it again after the engine had it hidden: its tab shown
//! again, its window uncovered or brought back from another space, a notice over it taken
//! away ([`BrowserView::follow_sight`], which the page's sight calls as it changes). It goes
//! over every page that comes back so, from the first frame it's shown in: the app can't tell a
//! page that kept its frame from one whose frame went (Chromium says neither, and both take a
//! few refreshes to say they drew), and a picture that showed only once a page was late would
//! come in over pages already drawn. So coming back is always the same short coming into focus,
//! never a blank. A page an agent kept awake meanwhile never stopped drawing, and comes back as
//! it is.
//!
//! The picture is taken while the page is in sight, so taking it changes nothing the page sees:
//! [`SETTLE`] after it comes into sight, loads, is scrolled or changes its address or title. The
//! engine's picture is the page's whole size; it's made [`WIDEST`] across, blurred ([`BLUR`])
//! and kept as a JPEG of a few KB, in memory only, never on disk, and let go of with the page.

use std::io::Cursor;
use std::sync::Arc;
use std::time::{Duration, Instant};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use gpui_kit::{
    AnyElement, Bounds, Context, IntoElement as _, ParentElement as _, Pixels, RenderImage, Size,
    Styled as _, Task, Window, canvas, div, px,
};
use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;
use image::{ImageFormat, Rgba};

use super::view::BrowserView;

/// How long the picture takes to fade once the page drew.
const FADE: Duration = Duration::from_millis(180);

/// How long the picture waits for the page to say it drew before it fades all the same: a
/// page whose renderer makes no frame (a PDF's) or says nothing.
const PATIENCE: Duration = Duration::from_millis(400);

/// How long after the page came into sight, loaded, was scrolled or changed its picture is
/// taken, so it shows the page settled.
const SETTLE: Duration = Duration::from_millis(1200);

/// How wide a kept picture is, in pixels: under the blur, as much as a page's whole width
/// shows, and a decode of a millisecond or less as the page comes back.
const WIDEST: u32 = 360;

/// How much the picture is blurred, in its own pixels (a standard deviation): some 20 points
/// over a page of usual size.
const BLUR: f32 = 6.;

/// How much of the picture's detail its JPEG keeps.
const QUALITY: u8 = 80;

/// The picture over a page coming back into sight.
struct Reveal {
    image: Arc<RenderImage>,
    /// When the fade began: as the page said it drew, or once [`PATIENCE`] ran out.
    fading: Option<Instant>,
    /// What begins the fade once [`PATIENCE`] runs out.
    _patience: Task<()>,
}

/// A page's picture, and its showing over the page as it comes back.
#[derive(Default)]
pub struct StandIn {
    /// The page's picture, a blurred JPEG.
    picture: Option<Box<[u8]>>,
    reveal: Option<Reveal>,
    /// The next picture's taking, once it's due.
    taking: Option<Task<()>>,
    /// Whether the person sees the page, as its sight last said.
    in_sight: bool,
    /// Whether the engine has the page on screen, as its sight last said.
    on_screen: bool,
}

/// How much of the picture shows `since` the fade began: all of it at first, none once [`FADE`]
/// has gone, easing out (a cubic), so the page comes through fast and settles.
fn shown_after(since: Duration) -> f32 {
    let t = (since.as_secs_f32() / FADE.as_secs_f32()).clamp(0., 1.);
    (1. - t).powi(3)
}

impl StandIn {
    /// Whether a picture is over the page.
    pub fn revealing(&self) -> bool {
        self.reveal.is_some()
    }
}

impl BrowserView {
    /// Follows the page's sight as it changes: the page's picture goes over it as the person
    /// sees it again after the engine had it hidden, and its next picture is due as it comes into
    /// sight; out of sight, both go.
    pub(super) fn follow_sight(&mut self, cx: &mut Context<Self>) {
        let (in_sight, on_screen) = (self.drawn(), self.on_screen());
        let was = std::mem::replace(&mut self.stand_in.in_sight, in_sight);
        let hidden = !std::mem::replace(&mut self.stand_in.on_screen, on_screen);
        if in_sight && !was {
            if hidden {
                self.cover(cx);
            }
            self.picture_due(cx);
        } else if !in_sight {
            self.stand_in.reveal = None;
            self.stand_in.taking = None;
        }
    }

    /// Puts the page's picture over it, if it has one, until it says it drew or [`PATIENCE`]
    /// runs out.
    fn cover(&mut self, cx: &mut Context<Self>) {
        let Some(picture) = &self.stand_in.picture else {
            return;
        };
        let image = match decode(picture) {
            Ok(image) => image,
            Err(why) => {
                log::warn!("a page's picture didn't decode: {why}");
                return;
            }
        };
        let patience = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(PATIENCE).await;
            let _ = this.update(cx, BrowserView::drawn_again);
        });
        self.stand_in.reveal = Some(Reveal { image, fading: None, _patience: patience });
    }

    /// The page drew since it came back into sight, or [`PATIENCE`] ran out: its picture fades.
    pub(super) fn drawn_again(&mut self, cx: &mut Context<Self>) {
        if let Some(reveal) = &mut self.stand_in.reveal
            && reveal.fading.is_none()
        {
            reveal.fading = Some(Instant::now());
            cx.notify();
        }
    }

    /// The page's picture over it while it comes back, an element of the page's `size`, to be
    /// drawn over its place; nothing once it's gone. Its corners are the page's. Frames are asked
    /// for only while it fades.
    pub(super) fn stand_in(&mut self, size: Size<Pixels>, window: &mut Window) -> Option<AnyElement> {
        let reveal = self.stand_in.reveal.as_ref()?;
        let seen = reveal.fading.map_or(1., |fading| shown_after(fading.elapsed()));
        if seen <= 0. {
            self.stand_in.reveal = None;
            return None;
        }
        if reveal.fading.is_some() {
            window.request_animation_frame();
        }
        let image = reveal.image.clone();
        let radius = px(crate::theme::CARD_RADIUS);
        let radii = self.rounded.map(|&round| if round { radius } else { px(0.) });
        let picture = canvas(
            |_, _, _| (),
            move |bounds: Bounds<Pixels>, (), window, _| {
                if let Err(why) = window.paint_image(bounds, bounds, radii, image, 0, false) {
                    log::warn!("a page's picture didn't paint: {why}");
                }
            },
        )
        .size_full();
        let over = div().w(size.width).h(size.height).opacity(seen).child(picture);
        Some(over.into_any_element())
    }

    /// Takes the page's picture [`SETTLE`] from now, while it's in sight, unless one is due
    /// sooner: a page that keeps changing (a title that counts, a scroll) still has one taken.
    pub(super) fn picture_due(&mut self, cx: &mut Context<Self>) {
        if !self.stand_in.in_sight || self.stand_in.taking.is_some() {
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

    /// Asks the engine for the page's picture, made smaller and blurred off the main thread. A
    /// page loading has its picture taken once its load ends, which asks for one; a page in
    /// responsive mode, which is shown no picture, has none taken.
    fn take_picture(&mut self, cx: &mut Context<Self>) {
        if self.page.loading || self.responsive.mode.is_some() || !self.is_open(cx) {
            return;
        }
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

/// The engine's picture, base64 of a JPEG of the page's whole size, made [`WIDEST`] across,
/// blurred by [`BLUR`] and kept as a JPEG.
fn shrink(base64: &str) -> Result<Box<[u8]>, String> {
    let bytes = STANDARD.decode(base64).map_err(|why| why.to_string())?;
    let image = image::load_from_memory_with_format(&bytes, ImageFormat::Jpeg).map_err(|why| why.to_string())?;
    let height = (u64::from(image.height()) * u64::from(WIDEST) / u64::from(image.width().max(1))).max(1);
    let small = image
        .resize_exact(WIDEST, u32::try_from(height).unwrap_or(1), FilterType::Triangle)
        .into_rgb8();
    let blurred = image::imageops::fast_blur(&small, BLUR);
    let mut jpeg = Vec::new();
    JpegEncoder::new_with_quality(&mut Cursor::new(&mut jpeg), QUALITY)
        .encode_image(&blurred)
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
    use std::time::Duration;

    use super::{FADE, WIDEST, decode, shown_after, shrink};
    use base64::Engine as _;
    use base64::engine::general_purpose::STANDARD;

    /// The fade starts with all of the picture, gives most of it up early and settles, and is
    /// gone at its end and after.
    #[test]
    fn the_picture_fades_out_easing() {
        assert!((shown_after(Duration::ZERO) - 1.).abs() < f32::EPSILON);
        let half = shown_after(FADE / 2);
        assert!(half < 0.2, "most of it gone halfway: {half}");
        assert!(shown_after(FADE) <= 0.);
        assert!(shown_after(FADE * 2) <= 0.);
    }

    /// The engine's whole-size picture is kept `WIDEST` across, its shape kept, blurred so an
    /// edge in it is soft, and decodes as GPUI paints it.
    #[test]
    fn a_page_picture_is_kept_smaller_blurred_and_decodes() {
        let page = image::RgbImage::from_fn(2688, 2004, |x, _| {
            if x < 1344 { image::Rgb([0, 0, 0]) } else { image::Rgb([255, 255, 255]) }
        });
        let mut jpeg = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut std::io::Cursor::new(&mut jpeg), 70)
            .encode_image(&page)
            .unwrap();
        let kept = shrink(&STANDARD.encode(&jpeg)).unwrap();
        let read = image::load_from_memory(&kept).unwrap().to_rgb8();
        assert_eq!((read.width(), read.height()), (WIDEST, 268));
        let at_edge = read.get_pixel(WIDEST / 2, 134)[0];
        assert!((60..=200).contains(&at_edge), "the edge is soft: {at_edge}");
        let size = decode(&kept).unwrap().size(0);
        assert_eq!((size.width.0, size.height.0), (360, 268));
    }
}
