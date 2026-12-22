//! How a worktree's terminal group behaves (Settings → Terminal): which side of the group its
//! list of terminals sits on, and whether a terminal the person opens is closed by its daemon once
//! its program has ended a while, and after how long: what the Mac asks of the daemon as the
//! person opens one (`CloseAfterExit`).

use std::time::Duration;

use gpui_kit::component::native_menu::NativeMenu;
use gpui_kit::{Action, App};
use koyo_term_control::CloseAfterExit;
use serde::{Deserialize, Serialize};

use super::{checked_menu, update};

/// The side of a terminal group its list of terminals sits on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ListSide {
    Left,
    #[default]
    Right,
}

/// Puts the terminal groups' lists on a side, from a menu.
#[derive(Clone, Debug, PartialEq, Action)]
#[action(namespace = settings, no_json)]
pub struct SetTerminalListSide(pub ListSide);

impl ListSide {
    pub const ALL: [ListSide; 2] = [ListSide::Left, ListSide::Right];

    pub fn label(self) -> &'static str {
        match self {
            ListSide::Left => "Left",
            ListSide::Right => "Right",
        }
    }

    /// The other side.
    pub fn other(self) -> ListSide {
        match self {
            ListSide::Left => ListSide::Right,
            ListSide::Right => ListSide::Left,
        }
    }

    /// The sides, with `self` checked.
    pub fn menu(self) -> NativeMenu {
        checked_menu(ListSide::ALL, self, ListSide::label, |side| {
            Box::new(SetTerminalListSide(side))
        })
    }
}

/// How long a terminal whose program ended stays before it's cleaned up: one of the times
/// Settings offers, or none, closed as its program ends.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum CleanUpAfter {
    #[serde(rename = "now")]
    Immediately,
    #[serde(rename = "5m")]
    FiveMinutes,
    #[serde(rename = "15m")]
    FifteenMinutes,
    #[default]
    #[serde(rename = "30m")]
    ThirtyMinutes,
    #[serde(rename = "1h")]
    OneHour,
    #[serde(rename = "4h")]
    FourHours,
    #[serde(rename = "12h")]
    TwelveHours,
}

/// Sets how long an ended terminal stays, from a menu.
#[derive(Clone, Debug, PartialEq, Action)]
#[action(namespace = settings, no_json)]
pub struct SetTerminalCleanUpAfter(pub CleanUpAfter);

impl CleanUpAfter {
    pub const ALL: [CleanUpAfter; 7] = [
        CleanUpAfter::Immediately,
        CleanUpAfter::FiveMinutes,
        CleanUpAfter::FifteenMinutes,
        CleanUpAfter::ThirtyMinutes,
        CleanUpAfter::OneHour,
        CleanUpAfter::FourHours,
        CleanUpAfter::TwelveHours,
    ];

    pub fn label(self) -> &'static str {
        match self {
            CleanUpAfter::Immediately => "Immediately",
            CleanUpAfter::FiveMinutes => "5 minutes",
            CleanUpAfter::FifteenMinutes => "15 minutes",
            CleanUpAfter::ThirtyMinutes => "30 minutes",
            CleanUpAfter::OneHour => "1 hour",
            CleanUpAfter::FourHours => "4 hours",
            CleanUpAfter::TwelveHours => "12 hours",
        }
    }

    pub fn duration(self) -> Duration {
        let minutes = match self {
            CleanUpAfter::Immediately => 0,
            CleanUpAfter::FiveMinutes => 5,
            CleanUpAfter::FifteenMinutes => 15,
            CleanUpAfter::ThirtyMinutes => 30,
            CleanUpAfter::OneHour => 60,
            CleanUpAfter::FourHours => 4 * 60,
            CleanUpAfter::TwelveHours => 12 * 60,
        };
        Duration::from_secs(minutes * 60)
    }

    /// The times, with `self` checked.
    pub fn menu(self) -> NativeMenu {
        checked_menu(CleanUpAfter::ALL, self, CleanUpAfter::label, |after| {
            Box::new(SetTerminalCleanUpAfter(after))
        })
    }
}

/// Whether a terminal the person opens is closed by its daemon once its program ended, its tab or
/// its line in its group going with it, and how long after it ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct TerminalCleanUp {
    pub enabled: bool,
    pub after: CleanUpAfter,
}

impl Default for TerminalCleanUp {
    fn default() -> Self {
        TerminalCleanUp {
            enabled: true,
            after: CleanUpAfter::default(),
        }
    }
}

impl TerminalCleanUp {
    /// When the daemon closes a terminal the person opens now, once its program ended.
    pub fn close_after_exit(self) -> CloseAfterExit {
        if self.enabled {
            CloseAfterExit::After(self.after.duration())
        } else {
            CloseAfterExit::Never
        }
    }
}

pub(super) fn init(cx: &mut App) {
    cx.on_action(|SetTerminalListSide(side): &SetTerminalListSide, cx| {
        update(cx, |settings| settings.terminal_list_side = *side);
    });
    cx.on_action(
        |SetTerminalCleanUpAfter(after): &SetTerminalCleanUpAfter, cx| {
            update(cx, |settings| settings.terminal_clean_up.after = *after);
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_times_offered_are_kept_by_their_short_names_and_grow() {
        let kept = serde_json::to_string(&CleanUpAfter::ALL).unwrap();
        assert_eq!(kept, r#"["now","5m","15m","30m","1h","4h","12h"]"#);
        let lengths: Vec<_> = CleanUpAfter::ALL
            .iter()
            .map(|after| after.duration())
            .collect();
        assert!(lengths.is_sorted());
        let off = TerminalCleanUp {
            enabled: false,
            ..TerminalCleanUp::default()
        };
        assert_eq!(off.close_after_exit(), CloseAfterExit::Never);
        let half_an_hour = CloseAfterExit::After(Duration::from_mins(30));
        assert_eq!(TerminalCleanUp::default().close_after_exit(), half_an_hour);
        assert_eq!(ListSide::default(), ListSide::Right, "beside the terminal, as VS Code has it");
    }
}
