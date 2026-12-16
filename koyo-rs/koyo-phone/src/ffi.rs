//! The C boundary the iPhone app links (`include/koyo_phone.h`, which says what each function
//! asks of its caller): a phone started with its key's seed, its folder, its name and its build,
//! and a callback handed each update; one function that takes a request as JSON and
//! answers as JSON; one that frees what the library gave; and one that stops the phone.
//! Updates cross as JSON, a terminal's screen as its packed bytes (`packed`). Three more draw
//! nothing of the phone's: the cell a font makes, a sprite's shapes in a cell, and the colours a
//! terminal starts from, as the Mac's renderer has them (`koyo-term-look`).

use std::ffi::{CStr, CString, c_char, c_void};
use std::path::PathBuf;

use koyo_pool_api::Build;
use serde::Serialize;

use crate::error::PhoneError;
use crate::phone::{Config, Phone};
use crate::request::{Answer, Request};
use crate::update::Update;

/// An update as JSON: an [`Update`] other than a frame.
pub const UPDATE_JSON: u32 = 1;
/// A terminal's screen, packed (`packed`).
pub const UPDATE_FRAME: u32 = 2;

/// What the app is handed each update with: its context, the kind, and the bytes, which are
/// the library's and good only for the call.
pub type Updated =
    unsafe extern "C" fn(context: *mut c_void, kind: u32, bytes: *const u8, len: usize);

/// A phone the app started.
pub struct KoyoPhone {
    phone: Phone,
}

/// The app's callback and its context, called from the phone's feed thread.
struct Callback {
    updated: Updated,
    context: *mut c_void,
}

// SAFETY: the header has the app promise that its callback, with its context, may be called
// from the phone's feed thread, one call at a time, until `koyo_phone_stop` returns.
unsafe impl Send for Callback {}

impl Callback {
    fn hand(&self, update: &Update) {
        let json;
        let (kind, bytes): (u32, &[u8]) = match update {
            Update::Frame { packed, .. } => (UPDATE_FRAME, packed),
            other => {
                json = serde_json::to_vec(other).unwrap_or_default();
                (UPDATE_JSON, &json)
            }
        };
        // SAFETY: the app's callback, as it promised to take it: the bytes are valid for `len`
        // during the call, and the context is its own.
        unsafe { (self.updated)(self.context, kind, bytes.as_ptr(), bytes.len()) };
    }
}

/// The text `text` points to, as UTF-8.
///
/// # Safety
/// `text` is null or points to a zero-terminated string valid for the call.
unsafe fn text(text: *const c_char, what: &str) -> Result<String, String> {
    if text.is_null() {
        return Err(format!("no {what}"));
    }
    // SAFETY: the caller's promise: zero-terminated and valid for the call.
    let given = unsafe { CStr::from_ptr(text) };
    given
        .to_str()
        .map(str::to_owned)
        .map_err(|error| format!("the {what} isn't UTF-8: {error}"))
}

/// `text` given to the app, for it to free with `koyo_phone_free`; null when it holds a zero
/// byte, which JSON never does.
fn given(text: String) -> *mut c_char {
    CString::new(text).map_or(std::ptr::null_mut(), CString::into_raw)
}

/// Starts a phone. See `koyo_phone_start` in `include/koyo_phone.h`.
///
/// # Safety
/// As the header says: `seed` points to 32 bytes; `folder`, `name`, `release` and `commit` to
/// zero-terminated UTF-8; `error` is null or writable; the callback may be called with
/// `context` from the phone's feed thread until `koyo_phone_stop` returns.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn koyo_phone_start(
    seed: *const u8,
    folder: *const c_char,
    name: *const c_char,
    release: *const c_char,
    commit: *const c_char,
    updated: Updated,
    context: *mut c_void,
    error: *mut *mut c_char,
) -> *mut KoyoPhone {
    // SAFETY: the caller's promise for each argument, passed on.
    let started = unsafe { start(seed, folder, name, release, commit) };
    let callback = Callback { updated, context };
    match started.and_then(|(seed, config)| {
        Phone::start(&seed, config, move |update: &Update| callback.hand(update))
            .map_err(|failed| failed.to_string())
    }) {
        Ok(phone) => Box::into_raw(Box::new(KoyoPhone { phone })),
        Err(why) => {
            if !error.is_null() {
                // SAFETY: the caller's promise: `error`, not null, is writable.
                unsafe { error.write(given(why)) };
            }
            std::ptr::null_mut()
        }
    }
}

/// The seed and the configuration the arguments give, the build as its release and its commit.
/// A null or empty `commit` defaults to the commit this library was compiled from (`crate::COMMIT`).
///
/// # Safety
/// As `koyo_phone_start`'s.
unsafe fn start(
    seed: *const u8,
    folder: *const c_char,
    name: *const c_char,
    release: *const c_char,
    commit: *const c_char,
) -> Result<([u8; 32], Config), String> {
    if seed.is_null() {
        return Err("no seed".to_owned());
    }
    // SAFETY: the caller's promise: `seed` points to 32 bytes.
    let seed = unsafe { seed.cast::<[u8; 32]>().read_unaligned() };
    // SAFETY: the caller's promise for each string.
    let (folder, name, release, commit) = unsafe {
        (
            text(folder, "folder")?,
            text(name, "name")?,
            text(release, "release")?,
            if commit.is_null() {
                String::new()
            } else {
                text(commit, "commit")?
            },
        )
    };
    let commit = if commit.is_empty() {
        crate::COMMIT
    } else {
        commit.as_str()
    };
    let build = Build {
        release: release.parse()?,
        commit: commit.parse()?,
    };
    let config = Config::new(PathBuf::from(folder), name.parse()?, build);
    Ok((seed, config))
}

/// A request's outcome as the boundary writes it: the answer, or the error's case, for the app
/// to switch on, and the sentence it says, for the app to show.
#[derive(Serialize)]
#[serde(untagged)]
enum Outcome<'a> {
    Answered {
        #[serde(rename = "Ok")]
        answer: &'a Answer,
    },
    Failed {
        #[serde(rename = "Err")]
        error: &'a PhoneError,
        says: String,
    },
}

/// `answer` as `koyo_phone_request` answers it: `{"Ok": <Answer>}`, or `{"Err": <PhoneError>,
/// "says": "<its sentence>"}`.
pub fn outcome(answer: &Result<Answer, PhoneError>) -> String {
    let outcome = match answer {
        Ok(answer) => Outcome::Answered { answer },
        Err(error) => Outcome::Failed {
            error,
            says: error.to_string(),
        },
    };
    serde_json::to_string(&outcome).unwrap_or_default()
}

/// Does what a request asks. See `koyo_phone_request` in `include/koyo_phone.h`.
///
/// # Safety
/// `phone` is what `koyo_phone_start` gave and not yet stopped; `request` points to
/// zero-terminated UTF-8. The answer is the caller's, freed with `koyo_phone_free`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn koyo_phone_request(
    phone: *const KoyoPhone,
    request: *const c_char,
) -> *mut c_char {
    // SAFETY: the caller's promise: a phone `koyo_phone_start` gave, not yet stopped.
    let Some(phone) = (unsafe { phone.as_ref() }) else {
        return std::ptr::null_mut();
    };
    // SAFETY: the caller's promise: zero-terminated UTF-8, valid for the call.
    let answer = unsafe { text(request, "request") }
        .and_then(|json| serde_json::from_str::<Request>(&json).map_err(|error| error.to_string()))
        .map_err(PhoneError::Request)
        .and_then(|request| phone.phone.request(request));
    given(outcome(&answer))
}

/// Frees what the library gave: an answer, or the reason a start failed.
///
/// # Safety
/// `text` is null or what the library gave, not freed before.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn koyo_phone_free(text: *mut c_char) {
    if !text.is_null() {
        // SAFETY: the caller's promise: the library gave it, as a `CString`, and it's freed once.
        drop(unsafe { CString::from_raw(text) });
    }
}

/// The cell a font makes, as every device measures it: in points, and in device pixels for a
/// sprite.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct KoyoPhoneCell {
    pub width: f32,
    pub height: f32,
    pub baseline: f32,
    pub underline: f32,
    pub stroke: f32,
    pub width_px: u32,
    pub height_px: u32,
    pub thickness_px: u32,
}

/// The cell of a font `size` points, whose `M` advances `advance`, `ascent` above the baseline
/// and `descent` below it, at `scale` device pixels a point. See `koyo_phone_cell` in
/// `include/koyo_phone.h`.
#[unsafe(no_mangle)]
pub extern "C" fn koyo_phone_cell(
    size: f32,
    advance: f32,
    ascent: f32,
    descent: f32,
    scale: f32,
) -> KoyoPhoneCell {
    let font = koyo_term_look::Font {
        size,
        advance,
        ascent,
        descent,
    };
    let metrics = koyo_term_look::Metrics::new(font, koyo_term_look::LINE_HEIGHT, scale);
    let cell = metrics.cell(scale);
    KoyoPhoneCell {
        width: metrics.cell_width,
        height: metrics.cell_height,
        baseline: metrics.baseline,
        underline: metrics.underline,
        stroke: metrics.stroke,
        width_px: cell.width,
        height_px: cell.height,
        thickness_px: cell.thickness,
    }
}

/// A terminal's default foreground and background, red, green and blue.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KoyoPhoneColorPair {
    pub foreground: [u8; 3],
    pub background: [u8; 3],
}

/// A terminal's default colours in either appearance.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KoyoPhoneColors {
    pub dark: KoyoPhoneColorPair,
    pub light: KoyoPhoneColorPair,
}

/// The colours every device starts a terminal from, untinted (`koyo_term_look`). See
/// `koyo_phone_colors` in `include/koyo_phone.h`.
#[unsafe(no_mangle)]
pub extern "C" fn koyo_phone_colors() -> KoyoPhoneColors {
    let pair = |colors: koyo_term_look::Colors| KoyoPhoneColorPair {
        foreground: colors.foreground,
        background: colors.background,
    };
    KoyoPhoneColors {
        dark: pair(koyo_term_look::DARK),
        light: pair(koyo_term_look::LIGHT),
    }
}

/// Packs the shapes of `character` in a cell `width` by `height` device pixels, its light lines
/// `thickness` thick, into `out` when they fit its `capacity`; how many bytes they take, 0 when
/// the font draws it. See `koyo_phone_sprite` in `include/koyo_phone.h`.
///
/// # Safety
/// `out` is null, or valid for writing `capacity` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn koyo_phone_sprite(
    character: u32,
    width: u32,
    height: u32,
    thickness: u32,
    out: *mut u8,
    capacity: usize,
) -> usize {
    let cell = koyo_term_look::Cell {
        width,
        height,
        thickness,
    };
    let Some(shapes) = char::from_u32(character).and_then(|c| koyo_term_look::draw(c, cell))
    else {
        return 0;
    };
    let packed = crate::packed::pack_sprite(&shapes);
    if !out.is_null() && packed.len() <= capacity {
        // SAFETY: the caller's promise: `out` is valid for `capacity` bytes, which hold these.
        unsafe { std::ptr::copy_nonoverlapping(packed.as_ptr(), out, packed.len()) };
    }
    packed.len()
}

/// Stops a phone: its connections close, and once this returns its callback is called no more,
/// unless it's called from within the callback, which then finishes its call and is called no
/// more.
///
/// # Safety
/// `phone` is null or what `koyo_phone_start` gave, not stopped before.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn koyo_phone_stop(phone: *mut KoyoPhone) {
    if !phone.is_null() {
        // SAFETY: the caller's promise: `koyo_phone_start` gave it, and it's stopped once.
        drop(unsafe { Box::from_raw(phone) });
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    #[test]
    fn an_error_crosses_with_its_case_and_the_sentence_it_says() {
        let failed: Value = serde_json::from_str(&outcome(&Err(PhoneError::NoHost))).unwrap();
        assert_eq!(
            failed,
            json!({ "Err": "no_host", "says": "no host of the pool is connected" })
        );
        let answered: Value = serde_json::from_str(&outcome(&Ok(Answer::Done))).unwrap();
        assert_eq!(answered, json!({ "Ok": "done" }));
    }

    #[test]
    fn a_sprite_crosses_packed_and_a_letter_doesnt() {
        let mut out = [0u8; 64];
        // SAFETY: `out` is valid for its length.
        let len = unsafe { koyo_phone_sprite(0x2588, 9, 17, 1, out.as_mut_ptr(), out.len()) };
        assert_eq!(&out[..len], &[1, 0, 0, 0xff, 0, 0, 0, 0, 9, 0, 17, 0]);
        // SAFETY: a null `out` is written nothing.
        let letter = unsafe { koyo_phone_sprite(u32::from('a'), 9, 17, 1, std::ptr::null_mut(), 0) };
        assert_eq!(letter, 0);
    }

    #[test]
    fn the_colours_cross_as_the_looks_pairs_dark_first_three_bytes_each() {
        let colors = koyo_phone_colors();
        assert_eq!(
            (colors.dark.foreground, colors.dark.background),
            (koyo_term_look::DARK.foreground, koyo_term_look::DARK.background)
        );
        assert_eq!(
            (colors.light.foreground, colors.light.background),
            (koyo_term_look::LIGHT.foreground, koyo_term_look::LIGHT.background)
        );
        assert_eq!(size_of::<KoyoPhoneColors>(), 12);
        assert_eq!(std::mem::offset_of!(KoyoPhoneColors, light), 6);
        assert_eq!(std::mem::offset_of!(KoyoPhoneColorPair, background), 3);
    }

    #[test]
    fn a_cell_is_as_tall_as_the_macs_with_no_leading() {
        let cell = koyo_phone_cell(13., 7.825_195, 12.377_93, 3.133_789, 3.);
        let room = (12.377_93 + 3.133_789) * koyo_term_look::LINE_HEIGHT;
        assert!((cell.height - room).abs() <= 0.5 / 3.);
        assert_eq!((cell.width_px, cell.height_px), (23, 56));
    }

    #[test]
    fn start_uses_compiled_commit_when_commit_is_empty_or_null() {
        let seed = [7u8; 32];
        let folder = CString::new("/tmp/koyo-phone-test").unwrap();
        let name = CString::new("Test Phone").unwrap();
        let release = CString::new("0.1.0").unwrap();
        let empty = CString::new("").unwrap();
        let bogus = CString::new("not-a-hash").unwrap();
        // SAFETY: valid 32-byte seed and zero-terminated strings.
        let (_, from_empty) = unsafe {
            start(
                seed.as_ptr(),
                folder.as_ptr(),
                name.as_ptr(),
                release.as_ptr(),
                empty.as_ptr(),
            )
        }
        .unwrap();
        assert_eq!(from_empty.build.commit.as_str(), crate::COMMIT);
        // SAFETY: valid 32-byte seed, zero-terminated strings, and null commit.
        let (_, from_null) = unsafe {
            start(
                seed.as_ptr(),
                folder.as_ptr(),
                name.as_ptr(),
                release.as_ptr(),
                std::ptr::null(),
            )
        }
        .unwrap();
        assert_eq!(from_null.build.commit.as_str(), crate::COMMIT);
        // SAFETY: valid 32-byte seed and zero-terminated strings.
        let err = unsafe {
            start(
                seed.as_ptr(),
                folder.as_ptr(),
                name.as_ptr(),
                release.as_ptr(),
                bogus.as_ptr(),
            )
        };
        assert!(err.is_err());
    }
}
