//! How much of what an agent did along the way shows in a chat (`koyo_agent::verbosity`), as the
//! Chat settings' menus choose it.

use gpui_kit::component::native_menu::NativeMenu;
use gpui_kit::{Action, NoAction};
use koyo_agent::verbosity::{Preset, Step, Verbosity};

use super::checked_menu;

/// Sets how much of the work shows in a chat, from the Chat settings' menus.
#[derive(Clone, Debug, PartialEq, Action)]
#[action(namespace = settings, no_json)]
pub struct SetChatVerbosity(pub Verbosity);

/// The presets, with the one `verbosity` is checked, or else a Custom item that says so.
pub fn chat_verbosity_menu(verbosity: Verbosity) -> NativeMenu {
    let presets = Preset::ALL
        .into_iter()
        .fold(NativeMenu::new(), |menu, preset| {
            let action = Box::new(SetChatVerbosity(preset.verbosity()));
            menu.menu_with_check(preset.label(), verbosity.preset() == Some(preset), action)
        });
    if verbosity.preset().is_some() {
        return presets;
    }
    presets
        .separator()
        .menu_with_disabled("Custom", true, Box::new(NoAction))
}

/// What a kind of step can show, with what `verbosity` shows of it checked.
pub fn chat_verbosity_step_menu(verbosity: Verbosity, step: Step) -> NativeMenu {
    checked_menu(
        step.choices().iter().copied(),
        verbosity.shows(step),
        |shows| step.says(shows),
        |shows| Box::new(SetChatVerbosity(verbosity.with(step, shows))),
    )
}

/// Whether a finished turn folds, with what `verbosity` does checked.
pub fn chat_verbosity_turns_menu(verbosity: Verbosity) -> NativeMenu {
    let folding = |fold_turns| Verbosity {
        fold_turns,
        ..verbosity
    };
    checked_menu(
        [false, true],
        verbosity.fold_turns,
        |fold| folding(fold).turns_label(),
        |fold| Box::new(SetChatVerbosity(folding(fold))),
    )
}
