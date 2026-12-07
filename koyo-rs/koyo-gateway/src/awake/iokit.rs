//! What macOS says of its power, and how its idle sleep is held off: the power sources and power
//! assertions of `IOKit`, and the notification the system posts when its power source changes.

use std::ffi::{CStr, c_char, c_int, c_void};
use std::fs::File;
use std::io;
use std::os::fd::{FromRawFd as _, OwnedFd};

use crate::net::read_on;

type CFTypeRef = *const c_void;
type CFStringRef = *const c_void;

/// `kCFStringEncodingUTF8`.
const UTF8: u32 = 0x0800_0100;
/// `kIOPMAssertionLevelOn`.
const LEVEL_ON: u32 = 255;
/// `kIOReturnSuccess`.
const SUCCESS: i32 = 0;
/// `NOTIFY_STATUS_OK`.
const NOTIFY_OK: u32 = 0;
/// `kIOPMAssertPreventUserIdleSystemSleep`: the system doesn't sleep for being idle. The display
/// still may, and a closed lid still sleeps.
const PREVENT_IDLE_SLEEP: &CStr = c"PreventUserIdleSystemSleep";
/// `kIOPSNotifyPowerSource`: posted when the power source changes, as AC power is connected or
/// disconnected.
const POWER_SOURCE_CHANGED: &CStr = c"com.apple.system.powersources.source";

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFStringCreateWithCString(
        allocator: *const c_void,
        text: *const c_char,
        encoding: u32,
    ) -> CFStringRef;
    fn CFStringGetCString(text: CFStringRef, buffer: *mut c_char, size: isize, encoding: u32)
    -> u8;
    fn CFRelease(object: CFTypeRef);
}

#[link(name = "IOKit", kind = "framework")]
unsafe extern "C" {
    fn IOPMAssertionCreateWithName(
        kind: CFStringRef,
        level: u32,
        name: CFStringRef,
        id: *mut u32,
    ) -> i32;
    fn IOPMAssertionRelease(id: u32) -> i32;
    fn IOPSCopyPowerSourcesInfo() -> CFTypeRef;
    fn IOPSGetProvidingPowerSourceType(snapshot: CFTypeRef) -> CFStringRef;
}

unsafe extern "C" {
    fn notify_register_file_descriptor(
        name: *const c_char,
        fd: *mut c_int,
        flags: c_int,
        token: *mut c_int,
    ) -> u32;
}

/// A CoreFoundation object this side owns, released when dropped.
struct Owned(CFTypeRef);

impl Owned {
    /// `object`, which the caller owns, unless the system gave none; `what` names it.
    fn new(object: CFTypeRef, what: &str) -> io::Result<Owned> {
        if object.is_null() {
            Err(io::Error::other(format!("the system gave no {what}")))
        } else {
            Ok(Owned(object))
        }
    }

    fn string(text: &CStr) -> io::Result<Owned> {
        // SAFETY: `text` is a C string the call copies before it returns; a null allocator is
        // the default one.
        let made = unsafe { CFStringCreateWithCString(std::ptr::null(), text.as_ptr(), UTF8) };
        Owned::new(made, "string")
    }
}

impl Drop for Owned {
    fn drop(&mut self) {
        // SAFETY: the object is not null, owned by this side, and released only here.
        unsafe { CFRelease(self.0) };
    }
}

/// A power assertion that holds off idle sleep. Dropped, it is let go; the system lets it go too
/// when the process ends.
pub struct Assertion(u32);

impl Assertion {
    /// Holds off idle sleep, the assertion listed as `name`.
    pub fn prevent_idle_sleep(name: &CStr) -> io::Result<Assertion> {
        let kind = Owned::string(PREVENT_IDLE_SLEEP)?;
        let name = Owned::string(name)?;
        let mut id = 0u32;
        // SAFETY: both strings are live CFStrings for the whole call; `id` is a local it writes.
        let result = unsafe { IOPMAssertionCreateWithName(kind.0, LEVEL_ON, name.0, &raw mut id) };
        if result == SUCCESS {
            Ok(Assertion(id))
        } else {
            Err(io::Error::other(format!(
                "IOKit refused the assertion: {result:#x}"
            )))
        }
    }
}

impl Drop for Assertion {
    fn drop(&mut self) {
        // SAFETY: the id is the assertion this made, released only here.
        let result = unsafe { IOPMAssertionRelease(self.0) };
        if result != SUCCESS {
            log::warn!("IOKit didn't let the assertion go: {result:#x}");
        }
    }
}

/// The power source the Mac draws on now, as `IOKit` names it: "AC Power", "Battery Power" or
/// "UPS Power".
pub fn power_source() -> io::Result<String> {
    // SAFETY: takes nothing, and returns a snapshot the caller owns, or null.
    let snapshot = Owned::new(unsafe { IOPSCopyPowerSourcesInfo() }, "power sources")?;
    // SAFETY: the snapshot is live; the string returned is the snapshot's, read below while
    // the snapshot still is.
    let kind = unsafe { IOPSGetProvidingPowerSourceType(snapshot.0) };
    if kind.is_null() {
        return Err(io::Error::other("the system named no power source"));
    }
    let mut name = [0u8; 64];
    // SAFETY: the string is live while `snapshot` is; the call writes at most the buffer's
    // length, its terminating zero included.
    let read = unsafe {
        CFStringGetCString(
            kind,
            name.as_mut_ptr().cast(),
            name.len().cast_signed(),
            UTF8,
        )
    };
    if read == 0 {
        return Err(io::Error::other("the power source's name doesn't read"));
    }
    let name = CStr::from_bytes_until_nul(&name).map_err(io::Error::other)?;
    Ok(name.to_string_lossy().into_owned())
}

/// Calls `changed`, from a thread of its own, each time the system says the power source
/// changed.
pub fn watch(changed: Box<dyn Fn() + Send>) -> io::Result<()> {
    let mut fd: c_int = -1;
    let mut token: c_int = 0;
    // SAFETY: the name is a C string; `fd` and `token` are locals the call writes.
    let status = unsafe {
        notify_register_file_descriptor(
            POWER_SOURCE_CHANGED.as_ptr(),
            &raw mut fd,
            0,
            &raw mut token,
        )
    };
    if status != NOTIFY_OK {
        return Err(io::Error::other(format!(
            "the system won't say when the power source changes: notify status {status}"
        )));
    }
    // SAFETY: `fd` is the descriptor the call opened for this registration, owned by nothing
    // else.
    let notified = File::from(unsafe { OwnedFd::from_raw_fd(fd) });
    read_on(
        "gateway-power",
        "power source changes",
        notified,
        |_| true,
        changed,
    )
}
