//! Terminal: which side of a worktree's terminal group its list of terminals sits on, and
//! whether a terminal the person opens is closed once its program ended, and how long after.

use gpui_kit::App;

use super::components::{MenuButton, SettingRow, SettingsSection};
use super::native_switch::NativeSwitch;
use crate::settings;

pub fn sections(cx: &App) -> Vec<SettingsSection> {
    vec![group(cx), clean_up(cx)]
}

fn group(cx: &App) -> SettingsSection {
    let side = settings::get(cx).terminal_list_side;
    SettingsSection::new("Terminal group").row(
        SettingRow::new("List of terminals")
            .description(
                "The side of a worktree's terminal group its terminals are listed on. Right-click \
                 the list to move it.",
            )
            .control(MenuButton::new("terminal-list-side", side.label(), |cx| {
                settings::get(cx).terminal_list_side.menu()
            })),
    )
}

fn clean_up(cx: &App) -> SettingsSection {
    let clean_up = settings::get(cx).terminal_clean_up;
    let off = !clean_up.enabled;
    SettingsSection::new("Clean-up")
        .row(
            SettingRow::new("Clean up ended terminals")
                .description(
                    "A terminal you open whose program ended goes once it has been ended a while, \
                     with its tab or its line in its group. It applies to terminals you open from \
                     now on; one an agent opens stays until it's closed.",
                )
                .control(NativeSwitch::new(
                    "terminal-clean-up",
                    |settings| settings.terminal_clean_up.enabled,
                    |settings, on| settings.terminal_clean_up.enabled = on,
                )),
        )
        .row(
            SettingRow::new("After")
                .disabled(off)
                .control(MenuButton::new(
                    "terminal-clean-up-after",
                    clean_up.after.label(),
                    |cx| settings::get(cx).terminal_clean_up.after.menu(),
                )),
        )
}
