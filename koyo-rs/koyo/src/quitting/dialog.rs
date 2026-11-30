//! The question a quit asks about what runs on without the app, and the words for what runs,
//! which a restart into an update says too.

use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::{
    App, Context, FontWeight, IntoElement, ParentElement as _, Render, SharedString, Styled as _,
    Window, div, px,
};

use super::OnQuit;
use crate::modal::{self, Button, FOOTER, HEADING_LINE, LINE, PADDING, SMALL_LINE, Tone};
use crate::{settings, theme};

pub(super) const WIDTH: f32 = 480.;
pub(super) const GAP: f32 = 8.;
/// Its heading, what runs on up to two lines, the choice to remember and the footer.
pub(super) const HEIGHT: f32 = 2. * PADDING
    + HEADING_LINE
    + GAP
    + 2. * LINE
    + GAP
    + SMALL_LINE
    + 2. * GAP
    + LINE
    + 2. * GAP
    + FOOTER;

/// Stops everything and quits.
pub(super) type End = Box<dyn FnOnce(&mut App)>;

pub(crate) struct QuitDialog {
    /// The terminals still running, by name.
    pub(super) running: Vec<String>,
    /// The chats still at work, by title.
    pub(super) chats: Vec<String>,
    pub(super) remember: bool,
    /// Taken once it's chosen.
    pub(super) end: Option<End>,
}

impl QuitDialog {
    pub(super) fn what_runs(&self) -> SharedString {
        what_runs(&self.running, &self.chats)
    }

    /// Takes the choice in for good if asked to.
    fn chose(&self, choice: OnQuit, cx: &mut App) {
        if self.remember {
            settings::update(cx, |settings| settings.on_quit = choice);
        }
    }

    fn keep(&mut self, cx: &mut Context<Self>) {
        self.chose(OnQuit::Keep, cx);
        cx.quit();
    }

    /// Stops everything and quits, as its Stop Everything button does.
    pub(crate) fn end(&mut self, cx: &mut Context<Self>) {
        let Some(end) = self.end.take() else {
            return;
        };
        self.chose(OnQuit::End, cx);
        cx.notify();
        end(cx);
    }
}

/// What still runs, as a sentence: the terminals `running`, by name, and the chats `chats`, by
/// title.
pub(super) fn what_runs(running: &[String], chats: &[String]) -> SharedString {
    let names = [running, chats].concat().join(", ");
    let said = match (running.len(), chats.len()) {
        (1, 0) => format!("A terminal is still running: {names}"),
        (count, 0) => format!("{count} terminals are still running: {names}"),
        (0, 1) => format!("A chat is still running: {names}"),
        (0, count) => format!("{count} chats are still running: {names}"),
        (terminals, chats) => format!(
            "{} and {} are still running: {names}",
            counted(terminals, "terminal"),
            counted(chats, "chat")
        ),
    };
    if said.ends_with(['.', '!', '?', '…']) {
        said.into()
    } else {
        format!("{said}.").into()
    }
}

/// `count` of `what`, as "1 chat" or "2 chats".
fn counted(count: usize, what: &str) -> String {
    if count == 1 {
        format!("1 {what}")
    } else {
        format!("{count} {what}s")
    }
}

impl Render for QuitDialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = theme::palette(cx);
        let ending = self.end.is_none();
        div()
            .size_full()
            .flex()
            .flex_col()
            .gap(px(GAP))
            .child(modal::heading("Quit Koyo?"))
            .child(
                div()
                    .h(px(2. * LINE))
                    .overflow_hidden()
                    .child(self.what_runs()),
            )
            .child(
                modal::small_line()
                    .text_color(p.muted)
                    .child("They carry on while Koyo is closed, unless you stop everything."),
            )
            .child(
                div()
                    .mt(px(GAP))
                    .h(px(LINE))
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        Checkbox::new("quit-remember")
                            .label("Don't ask again")
                            .checked(self.remember)
                            .on_click(cx.listener(|this, checked: &bool, _, cx| {
                                this.remember = *checked;
                                cx.notify();
                            })),
                    )
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::NORMAL)
                            .text_color(p.muted)
                            .child("Settings → General changes it."),
                    ),
            )
            .child(div().flex_1())
            .child(
                modal::footer(None, p)
                    .child(modal::cancel("quit-cancel").disabled(ending))
                    .child(
                        Button::new("quit-keep", "Keep Running", Tone::Primary)
                            .disabled(ending)
                            .on_click(cx.listener(|this, _, _, cx| this.keep(cx))),
                    )
                    .child(
                        Button::new("quit-end", "Stop Everything", Tone::Danger)
                            .busy(ending)
                            .on_click(cx.listener(|this, _, _, cx| this.end(cx))),
                    ),
            )
    }
}
