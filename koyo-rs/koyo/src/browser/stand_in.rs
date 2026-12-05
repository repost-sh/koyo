//! What a page last looked like, blurred, shown over it as it comes back into sight until it
//! has drawn again, then faded away (`docs/native-pages.md` 5).
//!
//! The engine keeps the last frames of only a few pages out of sight, and lets the rest go, so
//! a page shown again after a while shows only its background until its next frame. Over that
//! gap the app shows the page's picture, blurred, in the page's place and at its corners, and
//! once the page says it drew (`HostEvent::Drawn`) fades it out over [`FADE`], easing out: the
//! page as it was, softened, comes into focus as the page as it is. It goes over every page
//! that comes back, from the first frame it's shown in: the app can't tell a page that kept its
//! frame from one whose frame went (Chromium says neither, and both take a few refreshes to say
//! they drew), and a picture that showed only once a page was late would come in over pages
//! already drawn. So coming back is always the same short coming into focus, never a blank.
//!
//! The picture is taken while the page is in sight, so taking it changes nothing the page
//! sees: never as it goes out of sight, when the engine would make it visible again to draw it.
//! A while after it loads, after it's scrolled or changes its address or title, after it comes
//! into sight, and every [`EVERY`] while it stays there. The engine's picture is the page's
//! whole size; it's made [`WIDEST`] across, blurred ([`BLUR`]) and kept as a JPEG, in memory
//! only, never on disk, and let go of with the page.

use std::io::Cursor;
use std::sync::Arc;
use std::time::{Duration, Instant};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use gpui_kit::{
    AnyElement, App, Bounds, Context, Corners, IntoElement as _, ParentElement as _, Pixels,
    RenderImage, Styled as _, Task, Window, canvas, div, px,
};
use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;
use image::{ImageFormat, Rgba, RgbaImage};

use super::view::BrowserView;

/// How long the picture takes to fade once the page drew.
pub const FADE: Duration = Duration::from_millis(180);

/// How long the picture waits for the page to say it drew before it fades all the same: a
/// page whose renderer makes no frame (a PDF's) or says nothing.
const PATIENCE: Duration = Duration::from_millis(400);

/// How long after the page loaded, was scrolled or changed, or came into sight its picture is
/// taken, so it shows the page settled.
const SETTLE: Duration = Duration::from_millis(1200);

/// How often the picture of a page that stays in sight is taken again.
const EVERY: Duration = Duration::from_secs(10);

/// How wide a kept picture is, in pixels: about a quarter of a page's pixels across, enough
/// for its layout, images and colours to read through the blur.
pub const WIDEST: u32 = 720;

/// How much the picture is blurred, in its own pixels (a standard deviation): some 20 points
/// over a page of usual size.
const BLUR: f32 = 12.;

/// How much of the picture's detail its JPEG keeps.
const QUALITY: u8 = 80;

/// The picture over a page coming back into sight.
struct Reveal {
    image: Arc<RenderImage>,
    began: Instant,
    /// When the fade began: as the page said it drew, or once [`PATIENCE`] ran out.
    fading: Option<Instant>,
}

/// A page's picture, and its showing over the page as it comes back.
#[derive(Default)]
pub struct StandIn {
    /// The page's picture, a blurred JPEG.
    picture: Option<Arc<[u8]>>,
    reveal: Option<Reveal>,
    /// The next picture's taking, once it's due, and when it's due.
    taking: Option<(Instant, Task<()>)>,
}

/// How much of the picture shows `since` the fade began: all of it at first, none once [`FADE`]
/// has gone, easing out (a cubic), so the page comes through fast and settles.
pub fn shown_after(since: Duration) -> f32 {
    let t = (since.as_secs_f32() / FADE.as_secs_f32()).clamp(0., 1.);
    (1. - t).powi(3)
}

impl StandIn {
    /// The page is coming back into sight: its picture, if it has one, goes over it.
    pub fn returning(&mut self, now: Instant) {
        if self.reveal.is_some() {
            return;
        }
        let Some(picture) = &self.picture else {
            log::debug!("a page comes back with no picture of it yet");
            return;
        };
        match decode(picture) {
            Ok(image) => {
                self.reveal = Some(Reveal { image, began: now, fading: None });
            }
            Err(why) => log::warn!("a page's picture didn't decode: {why}"),
        }
    }

    /// The page drew since it came back: the picture over it fades.
    pub fn drawn(&mut self, now: Instant) {
        let Some(reveal) = &mut self.reveal else {
            return;
        };
        if reveal.fading.is_none() {
            let since = now.saturating_duration_since(reveal.began);
            log::debug!("a page drew {} ms after it came back: its picture fades", since.as_millis());
            reveal.fading = Some(now);
        }
    }

    /// The page went out of sight: a picture still over it goes, and the next one waits for
    /// it to come back.
    pub fn left(&mut self, cx: &mut App) {
        if let Some(reveal) = self.reveal.take() {
            cx.drop_image(reveal.image, None);
        }
        self.taking = None;
    }

    /// Whether a picture is ready to go over the page, or is over it.
    pub fn revealing(&self) -> bool {
        self.reveal.is_some()
    }

    /// The picture over the page now and how much of it shows, moved on to `now`: all of it
    /// until the page drew, then less and less. The frames to come are asked for while it
    /// shows, and it's let go of once it's gone.
    fn showing(&mut self, now: Instant, window: &mut Window) -> Option<(Arc<RenderImage>, f32)> {
        let reveal = self.reveal.as_mut()?;
        window.request_animation_frame();
        let since = now.saturating_duration_since(reveal.began);
        if reveal.fading.is_none() && since >= PATIENCE {
            log::debug!("a page didn't say it drew {} ms after it came back: its picture fades", since.as_millis());
            reveal.fading = Some(now);
        }
        let shown = reveal.fading.map_or(1., |fading| shown_after(now.saturating_duration_since(fading)));
        if shown <= 0. {
            if let Some(reveal) = self.reveal.take() {
                let _ = window.drop_image(reveal.image);
            }
            return None;
        }
        Some((reveal.image.clone(), shown))
    }
}

impl BrowserView {
    /// The page drew since it came back into sight: its picture fades.
    pub(super) fn drawn_again(&mut self, cx: &mut Context<Self>) {
        if self.stand_in.revealing() {
            self.stand_in.drawn(Instant::now());
            cx.notify();
        }
    }

    /// The page's picture over it while it comes back, an element of the page's size `shown`,
    /// to be drawn over its place; nothing once it's gone. Its corners are the page's.
    pub(super) fn stand_in(&mut self, shown: Bounds<Pixels>, window: &mut Window) -> Option<AnyElement> {
        let page = shown;
        let (image, seen) = self.stand_in.showing(Instant::now(), window)?;
        let corners = self.rounded;
        let radius = px(crate::theme::CARD_RADIUS);
        let picture = canvas(
            |_, _, _| (),
            move |bounds: Bounds<Pixels>, (), window, _| {
                let radii = Corners {
                    top_left: if corners.top_left { radius } else { px(0.) },
                    top_right: if corners.top_right { radius } else { px(0.) },
                    bottom_left: if corners.bottom_left { radius } else { px(0.) },
                    bottom_right: if corners.bottom_right { radius } else { px(0.) },
                };
                if let Err(why) = window.paint_image(bounds, bounds, radii, image, 0, false) {
                    log::warn!("a page's picture didn't paint: {why}");
                }
            },
        )
        .size_full();
        let over = div().w(page.size.width).h(page.size.height).opacity(seen).child(picture);
        Some(over.into_any_element())
    }

    /// Takes the page's picture once it's due, while it's in sight, open and settled: [`SETTLE`]
    /// after a change, or [`EVERY`] after the last picture while nothing changes. A picture
    /// already due sooner stays due then, so a page that keeps changing (a title that counts,
    /// a scroll) still has one taken; one taken mid-load is skipped, and the load's end asks
    /// again.
    pub(super) fn picture_due(&mut self, why: Due, cx: &mut Context<Self>) {
        let due = Instant::now()
            + match why {
                Due::Changed => SETTLE,
                Due::Again => EVERY,
            };
        if (self.stand_in.taking.as_ref()).is_some_and(|(at, _)| *at <= due) {
            return;
        }
        let task = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(due.saturating_duration_since(Instant::now())).await;
            let _ = this.update(cx, |view, cx| {
                view.stand_in.taking = None;
                view.take_picture(cx);
            });
        });
        self.stand_in.taking = Some((due, task));
    }

    /// Asks the engine for the page's picture, made smaller and blurred off the main thread,
    /// then takes the next one in [`EVERY`]. A page coming into focus is looked at again a
    /// while on; one out of sight waits to come back, one loading for its load to end (which
    /// asks again), and one in responsive mode, which is shown no picture, has none taken.
    fn take_picture(&mut self, cx: &mut Context<Self>) {
        let still = !self.drawn() || !self.is_open(cx) || self.page.loading || self.responsive.mode.is_some();
        if still {
            return;
        }
        if self.stand_in.revealing() {
            self.picture_due(Due::Changed, cx);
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
            let Ok(Ok(answer)) = asked.await else {
                return;
            };
            let Some(data) = answer.get("data").and_then(serde_json::Value::as_str).map(str::to_owned) else {
                return;
            };
            let made = cx.background_executor().spawn(async move { shrink(&data) }).await;
            let _ = this.update(cx, |view, cx| {
                match made {
                    Ok(jpeg) => {
                        log::debug!("pane {}: a picture of {} KB kept", view.pane, jpeg.len() / 1024);
                        view.stand_in.picture = Some(jpeg);
                    }
                    Err(why) => log::warn!("a page's picture wasn't kept: {why}"),
                }
                if view.drawn() {
                    view.picture_due(Due::Again, cx);
                }
            });
        })
        .detach();
    }
}

/// Why a picture is due.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Due {
    /// The page loaded, was scrolled, changed its address or title, or came into sight.
    Changed,
    /// The last picture was taken a while ago.
    Again,
}

/// The engine's picture, base64 of a JPEG of the page's whole size, made [`WIDEST`] across,
/// blurred by [`BLUR`] and kept as a JPEG.
fn shrink(base64: &str) -> Result<Arc<[u8]>, String> {
    let bytes = STANDARD.decode(base64).map_err(|why| why.to_string())?;
    let image = image::load_from_memory_with_format(&bytes, ImageFormat::Jpeg).map_err(|why| why.to_string())?;
    let height = (u64::from(image.height()) * u64::from(WIDEST) / u64::from(image.width().max(1))).max(1);
    let small = image
        .resize_exact(WIDEST, u32::try_from(height).unwrap_or(1), FilterType::Triangle)
        .to_rgb8();
    let blurred = image::imageops::fast_blur(&small, BLUR);
    let mut jpeg = Vec::new();
    JpegEncoder::new_with_quality(&mut Cursor::new(&mut jpeg), QUALITY)
        .encode_image(&blurred)
        .map_err(|why| why.to_string())?;
    Ok(jpeg.into())
}

/// A kept picture as GPUI paints it: its pixels in the order GPUI's renderer takes, blue first.
fn decode(jpeg: &[u8]) -> Result<Arc<RenderImage>, String> {
    let image = image::load_from_memory_with_format(jpeg, ImageFormat::Jpeg).map_err(|why| why.to_string())?;
    let mut pixels: RgbaImage = image.to_rgba8();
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
        assert_eq!((read.width(), read.height()), (WIDEST, 536));
        let at_edge = read.get_pixel(WIDEST / 2, 268)[0];
        assert!((60..=200).contains(&at_edge), "the edge is soft: {at_edge}");
        let painted = decode(&kept).unwrap();
        let size = painted.size(0);
        assert_eq!((size.width.0, size.height.0), (720, 536));
    }
}
