//! The shell's side of the Settings tab (`docs/sidebar.md` 11.9): opened by ⌘,, the menus and
//! app control, or picked again if it's open; its pages shown from its own list, Back and Forward
//! walking them; closed by its ×, a middle click or, while it's shown, ⌘W or Escape, and left open
//! behind anything else shown (`model/settings_tab.rs`). Its row or tab comes after the space's loose pages.

use gpui_kit::{
    Context, Div, InteractiveElement as _, MouseButton, Stateful,
    StatefulInteractiveElement as _,
};

use super::{Shared, Shell};
use crate::model::{SettingsTab, Win};
use crate::navigation::SettingsPage;

/// `row`, the Settings tab's in a list of tabs: picked by a click and closed by a middle one, as a
/// loose page's is.
pub fn settings_row(row: Stateful<Div>, cx: &Context<Shell>) -> Stateful<Div> {
    row.on_click(cx.listener(|this, _, _, cx| {
        this.shared.update(cx, |shared, cx| {
            shared.open_settings_page(this.win, None, cx);
        });
    }))
    .on_mouse_down(
        MouseButton::Middle,
        cx.listener(|this, _, _, cx| {
            this.shared.update(cx, Shared::close_settings);
        }),
    )
}

/// `button`, the Settings tab's ×: pressed, the tab closes.
pub fn settings_close(button: Stateful<Div>, cx: &Context<Shell>) -> Stateful<Div> {
    button
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(cx.listener(|this, _, _, cx| {
            cx.stop_propagation();
            this.shared.update(cx, Shared::close_settings);
        }))
}

impl Shared {
    /// Opens the Settings tab on `page`, over the tab shown, as ⌘, does: picked again if it's
    /// open, on `page` if one's asked for, else on the page it shows, or the last one showed.
    pub(crate) fn open_settings_page(
        &mut self,
        by: Win,
        page: Option<SettingsPage>,
        cx: &mut Context<Self>,
    ) {
        if self.workspace.open_settings(page) {
            self.went(by, cx);
        }
    }

    /// Moves through the Settings tab's pages with `step`, as Back and Forward do, which reports
    /// whether it showed another page. Nothing while the tab isn't shown.
    pub(super) fn step_settings(
        &mut self,
        by: Win,
        step: impl FnOnce(&mut SettingsTab) -> bool,
        cx: &mut Context<Self>,
    ) {
        if self.workspace.settings_shown_mut(by).is_some_and(step) {
            self.went(by, cx);
        }
    }

    /// Closes the Settings tab, as its ×, ⌘W, Escape and app control's `settings_close` do: the
    /// tab it was shown over, if it was, shows again.
    pub(crate) fn close_settings(&mut self, cx: &mut Context<Self>) {
        if self.workspace.close_settings() {
            cx.notify();
        }
    }

    /// The Settings tab shows another page: Devices lists Koyo's simulators afresh each time it
    /// shows, and the window is drawn again.
    fn went(&mut self, by: Win, cx: &mut Context<Self>) {
        if self.shows(by, SettingsPage::Devices) {
            crate::devices::devices(cx).update(cx, crate::devices::Devices::refresh);
        }
        cx.notify();
    }

    /// Whether the Settings tab shows `page`.
    pub(super) fn shows(&self, by: Win, page: SettingsPage) -> bool {
        (self.workspace.settings_shown(by)).is_some_and(|tab| tab.page() == page)
    }
}

#[cfg(test)]
mod tests;
