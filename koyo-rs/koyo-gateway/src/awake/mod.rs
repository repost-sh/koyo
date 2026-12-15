//! Staying awake while plugged in (`docs/remote.md` 7.4, 10.1). A sleeping Mac is off the
//! tailnet and can't be woken through it, so while remote access is on, the Mac is plugged in
//! and the person has switched the option on, the gateway holds off idle sleep with a power
//! assertion. It lets go when the option goes off or the Mac goes to battery, as the system's
//! notifications of its power source say. A closed lid still sleeps.
//!
//! The option is a Mac's. On Linux there is none: a gateway's `Option<StayAwake>` is `None`
//! there, its status says so, and a request to set it is refused.

#[cfg(target_os = "macos")]
mod iokit;
#[cfg(target_os = "macos")]
mod mac;

#[cfg(target_os = "macos")]
pub use mac::{StayAwake, follow_power};

#[cfg(target_os = "linux")]
pub use linux::StayAwake;

#[cfg(target_os = "linux")]
mod linux {
    use koyo_pool_api::failure::Failure;

    /// The option, which Linux doesn't have: no value of this type is ever made.
    pub enum StayAwake {}

    impl StayAwake {
        pub fn on(&self) -> bool {
            match *self {}
        }

        pub fn set(&self, _on: bool) -> Result<(), Failure> {
            match *self {}
        }
    }
}
