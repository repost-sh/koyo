//! The two privacy grants the host works by (`docs/agent-desktop.md` 11): Accessibility, to
//! make the desktop and act in its apps, and Screen Recording, to show and photograph them.
//! The host reads what it holds, and never asks: asking is done by a process of the loader
//! started for that alone ([`ask`]), when the person asked for it in Koyo.

use std::time::Instant;

use koyo_desk_wire::link::{FromHost, LogLevel, Recording};

use crate::desktop;
use crate::host::Host;
use crate::sys;

/// The privacy grants the host holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Grants {
    pub accessibility: bool,
    pub screen_recording: Recording,
}

impl Grants {
    /// What the process holds, as two digits a probe's caller reads: `10` for Accessibility
    /// alone.
    pub fn said(self) -> String {
        format!(
            "{}{}",
            u8::from(self.accessibility),
            u8::from(self.records())
        )
    }

    pub fn read() -> Grants {
        // SAFETY: two plain reads of this process's grants; neither asks the person.
        unsafe {
            Grants {
                accessibility: sys::AXIsProcessTrusted() != 0,
                screen_recording: if sys::CGPreflightScreenCaptureAccess() {
                    Recording::Given
                } else {
                    Recording::Missing
                },
            }
        }
    }

    /// Whether anything may be asked of `ScreenCaptureKit`.
    pub fn records(self) -> bool {
        self.screen_recording == Recording::Given
    }

    /// The grants held once macOS says they're `read`: a refusal stands whatever it says of the
    /// grant, as macOS goes on refusing this process for as long as it lives.
    fn once_read(self, read: Grants) -> Grants {
        match self.screen_recording {
            Recording::Given | Recording::Missing => read,
            Recording::Refused => Grants {
                screen_recording: Recording::Refused,
                ..read
            },
        }
    }
}

impl Host {
    pub fn read_grants(&mut self) {
        self.grants_read = Instant::now();
        if self.desktop.is_none() && self.missing == desktop::LOCKED && !desktop::screen_locked() {
            desktop::remove_leftover_desktops(&self.state);
            self.make_desktop();
        }
        self.hold(self.grants.once_read(Grants::read()));
    }

    /// macOS refused the host a capture, whatever it says of the grant: from now on the host
    /// asks for none, each being refused with an alert of macOS's, and tells the app, which
    /// starts it again once the person gave the grant anew.
    pub fn refused_capture(&mut self) {
        if self.grants.screen_recording == Recording::Refused {
            return;
        }
        self.log(LogLevel::Warn, "macOS refused to let the agent desktop record the screen");
        self.hold(Grants {
            screen_recording: Recording::Refused,
            ..self.grants
        });
    }

    /// The host holds `grants` now: the app is told when that's news, and the desktop made once
    /// it can be.
    fn hold(&mut self, grants: Grants) {
        if grants == self.grants {
            return;
        }
        self.grants = grants;
        self.tell(&FromHost::Grants {
            accessibility: grants.accessibility,
            screen_recording: grants.screen_recording,
        });
        if grants.accessibility && self.desktop.is_none() {
            self.make_desktop();
        }
    }
}

/// Has macOS list this app for a grant, `accessibility` or `screen-recording`: what a process
/// of the loader started with `--ask <grant>` does, and all it does.
///
/// A process of its own, because macOS hears a process ask only once, and its helper that
/// lists an app for Screen Recording drops what it's asked without a word while it has any
/// alert up, of any app. Asked by the host that runs, a request that was dropped could never
/// be made again; asked afresh each time the person presses the button in Koyo, the next
/// press gets through. Once the app is listed, asking again does nothing.
///
/// Accessibility takes no more than checking whether the process is trusted: the first such
/// check a process makes lists its app, also after the person took it off the list. macOS's
/// own alert for it is kept out of this on purpose, being one that gets a Screen Recording
/// request dropped. Screen Recording has to be asked for, and macOS answers that with an
/// alert of its own.
pub fn ask(grant: &str) {
    // SAFETY: the first lists the app and asks nobody; the second asks the person, whose
    // answer the probes read, not this.
    unsafe {
        match grant {
            "accessibility" => {
                sys::AXIsProcessTrusted();
            }
            "screen-recording" => {
                sys::CGRequestScreenCaptureAccess();
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each capture macOS refuses puts an alert of its own up: once is all it takes to know.
    #[test]
    fn once_macos_refused_nothing_more_is_asked_for() {
        let read = |screen_recording| Grants {
            accessibility: true,
            screen_recording,
        };
        let mut held = read(Recording::Missing).once_read(read(Recording::Given));
        assert!(held.records(), "given meanwhile");
        held = read(Recording::Refused);
        for said in [Recording::Given, Recording::Missing, Recording::Given] {
            held = held.once_read(read(said));
            assert!(!held.records(), "macOS says it's {said:?}, and refuses all the same");
        }
        let taken = Grants {
            accessibility: false,
            ..read(Recording::Given)
        };
        assert!(!held.once_read(taken).accessibility, "the other grant is as it's read");
    }
}
