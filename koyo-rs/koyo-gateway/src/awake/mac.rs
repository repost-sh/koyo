//! The option on a Mac: kept in the gateway's settings file, off until switched on, and followed
//! by holding a power assertion while it is on and the Mac is plugged in. The assertion is the
//! process's, so the system lets it go when the gateway stops, however it stops.

use std::ffi::CStr;
use std::io;
use std::sync::Arc;

use koyo_gateway_control::GatewayDir;
use koyo_pool_api::failure::{ErrorCode, Failure};
use parking_lot::Mutex;

use super::iokit::{self, Assertion};
use crate::settings::Settings;

/// What the assertion is called where the system lists it, as `pmset -g assertions` does.
const ASSERTION: &CStr = c"Koyo remote access: staying awake while plugged in";

/// What powers the Mac.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Power {
    /// The wall.
    Ac,
    /// A battery: the Mac's own, or a UPS's, which it draws on once the wall's power is gone.
    Battery,
}

impl Power {
    /// The power source `IOKit` names `kind`: "AC Power", "Battery Power" or "UPS Power".
    pub fn named(kind: &str) -> Power {
        if kind == "AC Power" {
            Power::Ac
        } else {
            Power::Battery
        }
    }
}

/// Whether to hold off idle sleep: while the option is on and the Mac is plugged in.
pub fn holds(stay_awake: bool, power: Power) -> bool {
    stay_awake && power == Power::Ac
}

/// The option, and the assertion held for it.
pub struct StayAwake {
    dir: GatewayDir,
    held: Mutex<Held>,
}

struct Held {
    /// The gateway's settings as last kept, the option among them.
    settings: Settings,
    assertion: Option<Assertion>,
}

impl StayAwake {
    /// The option as `settings`, the gateway's in `dir`, have it. Nothing is held until it's
    /// followed.
    pub fn new(dir: &GatewayDir, settings: Settings) -> StayAwake {
        StayAwake {
            dir: dir.clone(),
            held: Mutex::new(Held {
                settings,
                assertion: None,
            }),
        }
    }

    pub fn on(&self) -> bool {
        self.held.lock().settings.stay_awake
    }

    /// Switches the option, kept first with the gateway's other settings so a restart finds it,
    /// then holds or lets go.
    pub fn set(&self, on: bool) -> Result<(), Failure> {
        let mut held = self.held.lock();
        let settings = Settings {
            stay_awake: on,
            ..held.settings
        };
        (settings.save(&self.dir))
            .map_err(|error| {
                Failure::new(ErrorCode::NotSaved, format!("Couldn't keep the option: {error}"))
            })?;
        held.settings = settings;
        held.follow();
        Ok(())
    }

    /// Holds off idle sleep, or lets go, as the option and the power source say now.
    pub fn follow(&self) {
        self.held.lock().follow();
    }
}

impl Held {
    fn follow(&mut self) {
        let power = match iokit::power_source() {
            Ok(kind) => Power::named(&kind),
            Err(error) => {
                log::warn!("can't tell what powers the Mac, so not holding off sleep: {error}");
                Power::Battery
            }
        };
        let hold = holds(self.settings.stay_awake, power);
        if hold == self.assertion.is_some() {
            return;
        }
        if !hold {
            self.assertion = None;
            let why = if self.settings.stay_awake {
                "on battery"
            } else {
                "the option is off"
            };
            log::info!("letting the Mac sleep: {why}");
            return;
        }
        match Assertion::prevent_idle_sleep(ASSERTION) {
            Ok(assertion) => {
                self.assertion = Some(assertion);
                log::info!("holding off idle sleep: the option is on and the Mac is plugged in");
            }
            Err(error) => log::error!("couldn't hold off idle sleep: {error}"),
        }
    }
}

/// Follows the power source from now on, and holds or lets go as it is now.
pub fn follow_power(stay_awake: &Arc<StayAwake>) -> io::Result<()> {
    let following = Arc::clone(stay_awake);
    iokit::watch(Box::new(move || following.follow()))?;
    stay_awake.follow();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sleep_is_held_off_only_while_the_option_is_on_and_the_mac_plugged_in() {
        assert!(holds(true, Power::Ac));
        assert!(!holds(true, Power::Battery), "held on battery");
        assert!(!holds(false, Power::Ac), "held with the option off");
        assert!(!holds(false, Power::Battery));
    }

    #[test]
    fn the_wall_is_ac_power_and_a_ups_is_a_battery() {
        assert_eq!(Power::named("AC Power"), Power::Ac);
        assert_eq!(Power::named("Battery Power"), Power::Battery);
        assert_eq!(Power::named("UPS Power"), Power::Battery);
    }
}
