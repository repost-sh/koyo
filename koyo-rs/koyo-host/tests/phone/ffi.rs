//! The phone's C boundary (`koyo-phone/include/koyo_phone.h`), called as the iPhone app calls
//! it: a phone started with its seed, folder, name and release and a callback, joined to a host
//! by its code through a JSON request, its devices read from the JSON updates the callback is
//! handed, and stopped.

use std::ffi::{CStr, CString, c_char, c_void};
use std::path::Path;
use std::sync::Mutex;
use std::sync::mpsc::{Receiver, Sender, channel};

use koyo_gateway_control::HEARTBEAT as WIRE_HEARTBEAT;
use koyo_host::daemons::Machine;
use koyo_phone::ffi::{
    UPDATE_JSON, koyo_phone_free, koyo_phone_request, koyo_phone_start, koyo_phone_stop,
};
use koyo_phone::{DeviceState, State, Update};

use super::{Host, PROGRAM, WAIT, agent_host, scratch};

/// Where the callback sends what it's handed: the kind and the bytes.
type Heard = Mutex<Sender<(u32, Vec<u8>)>>;

/// The callback the test hands the library.
unsafe extern "C" fn heard(context: *mut c_void, kind: u32, bytes: *const u8, len: usize) {
    // SAFETY: the context is the test's `Heard`, alive until the phone stops, and the bytes are
    // valid for `len` during the call, as the header says.
    let (heard, bytes) = unsafe {
        (
            &*context.cast::<Heard>(),
            std::slice::from_raw_parts(bytes, len),
        )
    };
    let _ = heard.lock().unwrap().send((kind, bytes.to_vec()));
}

/// The answer to `request`, as JSON, freed.
fn ask(phone: *const koyo_phone::ffi::KoyoPhone, request: &serde_json::Value) -> serde_json::Value {
    let request = CString::new(request.to_string()).unwrap();
    // SAFETY: a phone the test started and hasn't stopped, and a zero-terminated request.
    let answer = unsafe { koyo_phone_request(phone, request.as_ptr()) };
    assert!(!answer.is_null());
    // SAFETY: the library's zero-terminated answer, read before it's freed once.
    let text = unsafe { CStr::from_ptr(answer) }
        .to_str()
        .unwrap()
        .to_owned();
    // SAFETY: the library gave it, and it's freed once.
    unsafe { koyo_phone_free(answer) };
    serde_json::from_str(&text).unwrap()
}

/// The JSON updates until a state where `holds` holds.
fn until_state(heard: &Receiver<(u32, Vec<u8>)>, holds: impl Fn(&State) -> bool) -> State {
    loop {
        let (kind, bytes) = heard.recv_timeout(WAIT).unwrap();
        if kind != UPDATE_JSON {
            continue;
        }
        if let Update::State(state) = serde_json::from_slice(&bytes).unwrap()
            && holds(&state)
        {
            return state;
        }
    }
}

#[test]
fn the_c_boundary_starts_a_phone_joins_a_host_lists_its_devices_and_stops() {
    let program = Path::new(PROGRAM);
    let alpha = Host::start(
        &scratch("alpha"),
        "alpha",
        (program, &agent_host()),
        WIRE_HEARTBEAT,
        Machine::Mac,
    );
    let alpha = alpha.unwrap();
    let root = Scratch(scratch("ffi"));
    let (sent, heard_here) = channel();
    let heard_box: Box<Heard> = Box::new(Mutex::new(sent));
    let context: *mut Heard = Box::into_raw(heard_box);
    let seed = koyo_gateway_control::random::<32>().unwrap();
    let folder = CString::new(root.0.join("phone").display().to_string()).unwrap();
    let name = CString::new("Felipe\u{2019}s iPhone").unwrap();
    let release = CString::new("test").unwrap();
    let commit = CString::new(env!("KOYO_COMMIT")).unwrap();
    let mut error: *mut c_char = std::ptr::null_mut();
    // SAFETY: 32 bytes of seed, zero-terminated strings, a callback that takes the context the
    // test keeps alive until the phone stops, and a writable error.
    let phone = unsafe {
        koyo_phone_start(
            seed.as_ptr(),
            folder.as_ptr(),
            name.as_ptr(),
            release.as_ptr(),
            commit.as_ptr(),
            heard,
            context.cast(),
            &raw mut error,
        )
    };
    assert!(!phone.is_null() && error.is_null());
    until_state(&heard_here, |state| *state == State::Alone);

    let code = format!("{:#}", alpha.code(WAIT).unwrap());
    let joined = ask(phone, &serde_json::json!({ "join": { "code": code } }));
    assert_eq!(joined, serde_json::json!({ "Ok": "done" }));
    let host = alpha.device().unwrap();
    let state = until_state(&heard_here, |state| match state {
        State::Member { devices, .. } => devices
            .iter()
            .any(|device| device.key == host && device.state == DeviceState::Connected),
        State::Alone | State::Removed => false,
    });
    let State::Member { devices, .. } = state else {
        panic!("not a member: {state:?}");
    };
    assert!(devices.iter().any(|device| {
        device.state == DeviceState::ThisDevice && device.name.as_str() == "Felipe\u{2019}s iPhone"
    }));
    let refused = ask(phone, &serde_json::json!({ "no such request": {} }));
    assert!(refused["Err"]["request"].is_string(), "{refused}");

    // SAFETY: the phone the test started, stopped once; after it returns the callback is
    // called no more, so the context is the test's to free.
    unsafe { koyo_phone_stop(phone) };
    // SAFETY: the context the test made, which nothing holds any longer.
    drop(unsafe { Box::from_raw(context) });
}

/// A folder of the test's own, removed when dropped, the test failing or not.
struct Scratch(std::path::PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
