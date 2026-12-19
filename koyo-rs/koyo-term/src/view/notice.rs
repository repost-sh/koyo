//! What the view says over the terminal when it can't show it live: why it failed, that the
//! daemon can't be reached, or that the daemon can't serve this client, and what's to be done.

use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::{Sizable as _, Size};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Context, Div, InteractiveElement as _, IntoElement, ParentElement as _, SharedString,
    StatefulInteractiveElement as _, Styled as _, div, px,
};
use koyo_frame::Behind;

use super::{Link, TerminalView};

impl TerminalView {
    /// Whether the app's own daemon turned the view away as another build's.
    pub fn is_other_build(&self) -> bool {
        matches!(self.link, Link::Mismatch(None))
    }

    /// Whether the daemon can't be reached, so the view shows the terminal as it last was.
    pub fn is_offline(&self) -> bool {
        matches!(self.link, Link::Offline { .. })
    }

    /// What's said while the daemon can't be reached is `said` from now on: the host's name
    /// and how its link stands, as whoever shows the view words them; with none, it's said of
    /// the terminals, as of the app's own daemon.
    pub fn set_unreached(&mut self, said: Option<SharedString>, cx: &mut Context<Self>) {
        if self.unreached != said {
            self.unreached = said;
            cx.notify();
        }
    }

    /// The line said above the terminal, if any.
    pub fn notice(&self) -> Option<SharedString> {
        match &self.link {
            Link::Failed(message) => Some(message.clone()),
            Link::Replacing => Some("Restarting the terminals".into()),
            Link::Offline { .. } => Some(self.unreached.clone().unwrap_or_else(|| {
                "Can't reach the terminals; this one picks up here once they're back.".into()
            })),
            Link::Opening
            | Link::Waiting
            | Link::Attaching { .. }
            | Link::Attached { .. }
            | Link::Ended
            | Link::Mismatch(_) => None,
        }
    }

    /// The strip that says `message` above the terminal, in the view's flow, so it never covers
    /// what the terminal shows: the grid takes the room below it. While the terminals restart, a
    /// spinner turns beside it.
    pub(super) fn notice_strip(&self, message: SharedString) -> Div {
        let foreground = crate::paint::hsla(self.look.foreground());
        let restarting = matches!(self.link, Link::Replacing);
        div()
            .debug_selector(|| "terminal-notice".to_owned())
            .flex_shrink_0()
            .flex()
            .items_center()
            .gap_2()
            .px_2()
            .py_1()
            .text_color(foreground)
            .border_b_1()
            .border_color(foreground.opacity(0.2))
            .when(restarting, |strip| {
                strip.child(
                    Spinner::new()
                        .with_size(Size::Small)
                        .color(foreground.opacity(0.6)),
                )
            })
            .child(message)
    }

    /// The daemon can't serve this client: the side `behind` needs a newer Koyo, or, with
    /// none, the app's own daemon is another build's and a button replaces it (5.1).
    pub(super) fn mismatch(
        &self,
        behind: Option<&Behind>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let foreground = crate::paint::hsla(self.look.foreground());
        let background = crate::paint::hsla(self.look.background());
        let said: SharedString = match behind {
            Some(behind) => format!("{behind}.").into(),
            None => "Terminals are served by another build of Koyo; restart them to use this \
                     one. Their programs end, and the shells you opened start again."
                .into(),
        };
        let restart = behind.is_none().then(|| {
            div()
                .id("restart-terminals")
                .px_3()
                .py_1()
                .rounded_md()
                .border_1()
                .border_color(foreground.opacity(0.5))
                .cursor_pointer()
                .hover(move |style| style.bg(foreground.opacity(0.1)))
                .child("Restart terminals")
                .on_click(cx.listener(|this, _, _, cx| this.replace_daemon(cx)))
        });
        div()
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .p_4()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_start()
                    .gap_3()
                    .p_4()
                    .w_full()
                    .max_w(px(440.))
                    .rounded_md()
                    .border_1()
                    .border_color(foreground.opacity(0.3))
                    .bg(background)
                    .text_color(foreground)
                    .child(said)
                    .children(restart),
            )
    }
}
