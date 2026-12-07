//! The C boundary the iPhone app links (`include/koyo_phone.h`, which says what each function
//! asks of its caller): a phone started with its key's seed, its folder, its name and its
//! release, and a callback handed each update; one function that takes a request as JSON and
//! answers as JSON; one that frees what the library gave; and one that stops the phone.
//! Updates cross as JSON, a terminal's screen as its packed bytes (`packed`).

use std::ffi::{CStr, CString, c_char, c_void};
use std::path::PathBuf;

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
/// As the header says: `seed` points to 32 bytes; `folder`, `name` and `release` to
/// zero-terminated UTF-8; `error` is null or writable; the callback may be called with
/// `context` from the phone's feed thread until `koyo_phone_stop` returns.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn koyo_phone_start(
    seed: *const u8,
    folder: *const c_char,
    name: *const c_char,
    release: *const c_char,
    updated: Updated,
    context: *mut c_void,
    error: *mut *mut c_char,
) -> *mut KoyoPhone {
    // SAFETY: the caller's promise for each argument, passed on.
    let started = unsafe { start(seed, folder, name, release) };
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

/// The seed and the configuration the arguments give.
///
/// # Safety
/// As `koyo_phone_start`'s.
unsafe fn start(
    seed: *const u8,
    folder: *const c_char,
    name: *const c_char,
    release: *const c_char,
) -> Result<([u8; 32], Config), String> {
    if seed.is_null() {
        return Err("no seed".to_owned());
    }
    // SAFETY: the caller's promise: `seed` points to 32 bytes.
    let seed = unsafe { seed.cast::<[u8; 32]>().read_unaligned() };
    // SAFETY: the caller's promise for each string.
    let (folder, name, release) = unsafe {
        (
            text(folder, "folder")?,
            text(name, "name")?,
            text(release, "release")?,
        )
    };
    let config = Config::new(PathBuf::from(folder), name.parse()?, release.parse()?);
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
}
