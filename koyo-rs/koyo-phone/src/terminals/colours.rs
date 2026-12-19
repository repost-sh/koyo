//! What the phone's terminals are drawn in: the theme of the Mac each is on, as its look says it
//! (`Update::Look`), for the appearance the phone shows (`Request::Appearance`), the same colours
//! the Mac draws its own terminals in. Until a Mac's look comes, its terminals are drawn in Koyo's
//! own theme, the one every Mac starts on. A look or an appearance that changes recolours every
//! terminal it draws.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};

use koyo_app_api::Look;
use koyo_pool_api::DeviceId;
use koyo_term_session::{Colors, Command};
use koyo_themes::Theme;
use parking_lot::Mutex;

use super::Terminals;

/// The Macs' looks, and the phone's appearance.
#[derive(Default)]
pub(super) struct Colours {
    looks: Mutex<HashMap<DeviceId, Look>>,
    light: AtomicBool,
}

impl Terminals {
    /// What a terminal on `host` is drawn in now.
    pub(super) fn colors(&self, host: DeviceId) -> Colors {
        let dark = !self.colours.light.load(Ordering::Acquire);
        let looks = self.colours.looks.lock();
        looks.get(&host).map_or_else(
            || Theme::default_for(dark).colors,
            |look| if dark { look.dark } else { look.light },
        )
    }

    /// Takes up `look` as `host`'s, recolouring its terminals. A Mac that can't be reached says
    /// none, and its terminals stay in the look it last had.
    pub fn take_look(&self, host: DeviceId, look: Option<Look>) {
        let Some(look) = look else {
            return;
        };
        if self.colours.looks.lock().insert(host, look) != Some(look) {
            self.recolour(|on| *on == host);
        }
    }

    /// Takes up the phone's appearance, dark when `dark`, recolouring every terminal.
    pub fn take_appearance(&self, dark: bool) {
        if self.colours.light.swap(!dark, Ordering::AcqRel) == dark {
            self.recolour(|_| true);
        }
    }

    /// Has each terminal on a host `on` names drawn in what it's drawn in now.
    fn recolour(&self, on: impl Fn(&DeviceId) -> bool) {
        let attached: Vec<_> = (self.attached.lock().iter())
            .filter(|((host, _), _)| on(host))
            .map(|((host, _), attached)| (*host, attached.clone()))
            .collect();
        for (host, attached) in attached {
            attached.vt.send(Command::Colors(self.colors(host)));
        }
    }
}
