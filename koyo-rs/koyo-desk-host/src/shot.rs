//! Screenshots (`docs/agent-desktop.md` 10): a window, or the whole desktop put together from
//! its windows (a display-wide capture gives nothing for a desktop that isn't showing), as PNG.

use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use block2::RcBlock;
use objc2::rc::{Allocated, Retained};
use objc2::runtime::AnyObject;
use objc2::{class, msg_send};
use objc2_core_foundation::{CGPoint, CGRect, CGSize};

use koyo_desk_wire::link::{Answer, Refusal, RefusalCode, RequestId, Window};
use koyo_desk_wire::{Point, Rect, Size};

use crate::asks::recording_refused;
use crate::ns::{self, Obj};
use crate::sys;

/// How long a screenshot may take.
const WITHIN: Duration = Duration::from_secs(5);
/// `kCGImageAlphaPremultipliedFirst | kCGBitmapByteOrder32Little`: BGRA, as the captures are.
const BGRA: u32 = 2 | (2 << 12);

/// An object handed once from a completion queue to the main thread.
pub struct Handed(Obj);
// SAFETY: shareable content and images are immutable once made, and only passed on.
unsafe impl Send for Handed {}

/// Why `ScreenCaptureKit` gave nothing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    /// macOS doesn't let this process record the screen, and said so to the person: asked
    /// again, it refuses and says so again.
    Refused,
    /// Anything else, as it words it.
    Other(String),
}

/// `SCStreamErrorDomain`, and the code in it that says recording was declined.
const CAPTURE_ERRORS: &str = "com.apple.ScreenCaptureKit.SCStreamErrorDomain";
const DECLINED: isize = -3801;

impl Failure {
    /// What `error`, an `NSError`, says.
    fn of(error: &AnyObject) -> Failure {
        // SAFETY: an `NSError` answers its domain and description with strings, and its code.
        let (domain, code, words): (Obj, isize, Obj) = unsafe {
            (
                msg_send![error, domain],
                msg_send![error, code],
                msg_send![error, localizedDescription],
            )
        };
        if code == DECLINED && ns::text(&domain).as_deref() == Some(CAPTURE_ERRORS) {
            Failure::Refused
        } else {
            Failure::Other(ns::text(&words).unwrap_or_default())
        }
    }
}

pub type Slot = Arc<Mutex<Option<Result<Handed, Failure>>>>;

pub fn take(slot: &Slot) -> Option<Result<Obj, Failure>> {
    let handed = slot.lock().unwrap_or_else(PoisonError::into_inner).take();
    handed.map(|handed| handed.map(|handed| handed.0))
}

/// The windows `content` (shareable content) lists, and the one among such with this number.
pub fn shareable(content: &AnyObject) -> Vec<Obj> {
    // SAFETY: shareable content answers `windows` with an array of its windows.
    let windows: Obj = unsafe { msg_send![content, windows] };
    ns::items(&windows)
}

pub fn numbered(shareable: &[Obj], id: u32) -> Option<&Obj> {
    shareable.iter().find(|candidate| {
        // SAFETY: a shareable window answers `windowID`.
        let number: u32 = unsafe { msg_send![&***candidate, windowID] };
        number == id
    })
}

/// A block that puts what it's handed, or why it's handed nothing, into `slot` and wakes the
/// main thread.
pub fn into(slot: &Slot) -> RcBlock<dyn Fn(*mut AnyObject, *mut AnyObject)> {
    let slot = Arc::clone(slot);
    RcBlock::new(move |object: *mut AnyObject, error: *mut AnyObject| {
        // SAFETY: an object or nil, and an `NSError` or nil; a `CGImage` is an object too.
        let (object, error) = unsafe { (Retained::retain(object), error.as_ref()) };
        let handed = match (object, error) {
            (Some(object), _) => Ok(Handed(object)),
            (None, Some(error)) => Err(Failure::of(error)),
            (None, None) => Err(Failure::Other("ScreenCaptureKit gave nothing".into())),
        };
        *slot.lock().unwrap_or_else(PoisonError::into_inner) = Some(handed);
        ns::wake();
    })
}

enum Stage {
    /// Waiting for what can be captured.
    Listing(Slot),
    /// Waiting for each window's picture, front to back.
    Capturing(Vec<(Rect, Slot, Option<Obj>)>),
}

struct Shot {
    request: RequestId,
    windows: Vec<Window>,
    /// What the picture covers, among the displays, and its top left as the app counts it,
    /// from the desktop's.
    area: Rect,
    origin: Point,
    scale: u8,
    started: Instant,
    stage: Stage,
}

/// The screenshots that are done, each with its answer, and whether macOS refused one of them.
#[derive(Default)]
pub struct Done {
    pub answers: Vec<(RequestId, Result<Answer, Refusal>)>,
    pub refused: bool,
}

/// The screenshots under way.
#[derive(Default)]
pub struct Shots {
    shots: Vec<Shot>,
}

impl Shots {
    /// Starts a picture of `windows` (front to back) over `area`, which the app knows by
    /// `origin`.
    pub fn ask(
        &mut self,
        request: RequestId,
        windows: Vec<Window>,
        (area, origin): (Rect, Point),
        scale: u8,
    ) {
        let listed: Slot = Arc::default();
        // SAFETY: the class's own listing call, whose block the callee copies.
        unsafe {
            let _: () = msg_send![
                class!(SCShareableContent),
                getShareableContentExcludingDesktopWindows: true,
                onScreenWindowsOnly: false,
                completionHandler: &*into(&listed)
            ];
        }
        self.shots.push(Shot {
            request,
            windows,
            area,
            origin,
            scale: scale.clamp(1, 2),
            started: Instant::now(),
            stage: Stage::Listing(listed),
        });
    }

    /// Drops the screenshot of a caller that went away.
    pub fn cancel(&mut self, request: RequestId) {
        self.shots.retain(|shot| shot.request != request);
    }

    /// Moves the screenshots along: what became of those that are done.
    pub fn poll(&mut self) -> Done {
        let mut done = Done::default();
        self.shots.retain_mut(|shot| match shot.advance() {
            Ok(None) => true,
            Ok(Some(answer)) => {
                done.answers.push((shot.request, answer));
                false
            }
            Err(failure) => {
                done.refused |= failure == Failure::Refused;
                done.answers.push((shot.request, Err(failure.into())));
                false
            }
        });
        done
    }
}

impl From<Failure> for Refusal {
    fn from(failure: Failure) -> Refusal {
        match failure {
            Failure::Refused => recording_refused(),
            Failure::Other(words) => Refusal::new(RefusalCode::Failed, words),
        }
    }
}

impl Shot {
    /// Goes on as far as it can: its answer once it's done, or why it has none.
    fn advance(&mut self) -> Result<Option<Result<Answer, Refusal>>, Failure> {
        if self.started.elapsed() > WITHIN {
            return Ok(Some(Err(Refusal::new(
                RefusalCode::TimedOut,
                "the screenshot took too long",
            ))));
        }
        match &mut self.stage {
            Stage::Listing(listed) => {
                let Some(content) = take(listed).transpose()? else {
                    return Ok(None);
                };
                let shareable = shareable(&content);
                let scale = usize::from(self.scale);
                let parts = (self.windows.iter())
                    .filter_map(|window| {
                        let found = numbered(&shareable, window.id)?;
                        let slot: Slot = Arc::default();
                        capture(found, window.frame, scale, &slot);
                        Some((window.frame, slot, None))
                    })
                    .collect();
                self.stage = Stage::Capturing(parts);
                Ok(None)
            }
            Stage::Capturing(parts) => {
                for (_, slot, image) in parts.iter_mut() {
                    if image.is_none() {
                        *image = take(slot).transpose()?;
                    }
                }
                if parts.iter().any(|(_, _, image)| image.is_none()) {
                    return Ok(None);
                }
                let png = compose(parts, self.area, f64::from(self.scale));
                Ok(Some(png.map_or_else(
                    || {
                        Err(Refusal::new(
                            RefusalCode::Failed,
                            "the picture couldn't be made",
                        ))
                    },
                    |png| {
                        Ok(Answer::Screenshot {
                            png: png.into(),
                            origin: self.origin,
                            size: Size {
                                width: self.area.width,
                                height: self.area.height,
                            },
                            scale: self.scale,
                        })
                    },
                )))
            }
        }
    }
}

/// Asks for one window's picture; it comes to `slot`.
fn capture(shareable: &Obj, frame: Rect, scale: usize, slot: &Slot) {
    // SAFETY: `ScreenCaptureKit`'s own constructors, setters and screenshot call, whose block
    // the callee copies.
    unsafe {
        let filter: Allocated<AnyObject> = msg_send![class!(SCContentFilter), alloc];
        let filter: Obj = msg_send![filter, initWithDesktopIndependentWindow: &**shareable];
        let configuration: Obj = msg_send![class!(SCStreamConfiguration), new];
        let _: () = msg_send![&*configuration, setWidth: frame.width as usize * scale];
        let _: () = msg_send![&*configuration, setHeight: frame.height as usize * scale];
        let _: () = msg_send![&*configuration, setShowsCursor: false];
        crate::capture::alone(&configuration);
        crate::capture::srgb(&configuration);
        let _: () = msg_send![
            class!(SCScreenshotManager),
            captureImageWithFilter: &*filter,
            configuration: &*configuration,
            completionHandler: &*into(slot)
        ];
    }
}

/// The windows' pictures (front to back) drawn at their places over `area`, as PNG.
fn compose(parts: &[(Rect, Slot, Option<Obj>)], area: Rect, scale: f64) -> Option<Vec<u8>> {
    let (width, height) = (
        (area.width * scale).round() as usize,
        (area.height * scale).round() as usize,
    );
    // SAFETY: a bitmap context of that size in device RGB, which Core Graphics allocates and
    // we release; images drawn into rectangles inside it; the result encoded into data we own.
    unsafe {
        let space = ns::owned(sys::CGColorSpaceCreateDeviceRGB())?;
        let context = ns::owned(sys::CGBitmapContextCreate(
            std::ptr::null_mut(),
            width,
            height,
            8,
            0,
            ns::raw(&space),
            BGRA,
        ))?;
        let whole = CGRect {
            origin: CGPoint { x: 0.0, y: 0.0 },
            size: CGSize {
                width: width as f64,
                height: height as f64,
            },
        };
        sys::CGContextSetRGBFillColor(ns::raw(&context), 0.11, 0.11, 0.12, 1.0);
        sys::CGContextFillRect(ns::raw(&context), whole);
        for (frame, _, image) in parts.iter().rev() {
            let Some(image) = image else { continue };
            let rect = CGRect {
                origin: CGPoint {
                    x: (frame.x - area.x) * scale,
                    y: (area.height - (frame.y - area.y) - frame.height) * scale,
                },
                size: CGSize {
                    width: frame.width * scale,
                    height: frame.height * scale,
                },
            };
            sys::CGContextDrawImage(ns::raw(&context), rect, ns::raw(image));
        }
        let picture = ns::owned(sys::CGBitmapContextCreateImage(ns::raw(&context)))?;
        let data = ns::owned(sys::CFDataCreateMutable(std::ptr::null(), 0))?;
        let destination = ns::owned(sys::CGImageDestinationCreateWithData(
            ns::raw(&data),
            ns::raw(&ns::string("public.png")),
            1,
            std::ptr::null(),
        ))?;
        sys::CGImageDestinationAddImage(ns::raw(&destination), ns::raw(&picture), std::ptr::null());
        if !sys::CGImageDestinationFinalize(ns::raw(&destination)) {
            return None;
        }
        let length = usize::try_from(sys::CFDataGetLength(ns::raw(&data))).ok()?;
        Some(std::slice::from_raw_parts(sys::CFDataGetBytePtr(ns::raw(&data)), length).to_vec())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `code` in `domain`, as `ScreenCaptureKit` hands an error.
    fn error(domain: &str, code: isize) -> Obj {
        // SAFETY: `NSError`'s own constructor, which takes no user info.
        unsafe {
            msg_send![
                class!(NSError),
                errorWithDomain: &*ns::string(domain),
                code: code,
                userInfo: std::ptr::null::<AnyObject>()
            ]
        }
    }

    #[test]
    fn a_declined_capture_is_told_from_any_other_failure() {
        assert_eq!(Failure::of(&error(CAPTURE_ERRORS, DECLINED)), Failure::Refused);
        for other in [error(CAPTURE_ERRORS, -3802), error("NSCocoaErrorDomain", DECLINED)] {
            assert!(matches!(Failure::of(&other), Failure::Other(_)));
        }
        let refusal = Refusal::from(Failure::Refused);
        assert_eq!(
            refusal.code,
            RefusalCode::NotPermitted,
            "the agent is told the person mends it"
        );
    }

    #[test]
    fn what_a_capture_was_handed_comes_to_its_slot_an_error_too() {
        let slot = Slot::default();
        let declined = error(CAPTURE_ERRORS, DECLINED);
        into(&slot).call((std::ptr::null_mut(), ns::raw(&declined).cast_mut().cast()));
        assert_eq!(take(&slot).map(|handed| handed.map(drop)), Some(Err(Failure::Refused)));
        assert!(take(&slot).is_none(), "handed once");
    }
}
