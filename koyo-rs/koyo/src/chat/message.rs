//! A message a person sent, as the timeline shows it (`docs/chat.md` 5.3): a bubble of markdown,
//! drawn as an answer is, cut to a few lines until it's opened, what it attached above its words,
//! when it was sent, and as the pointer passes, going back to it and copying it.


use gpui_kit::assets::IconName;
use gpui_kit::component::text::{TextView, TextViewState};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Div, Entity, InteractiveElement as _, IntoElement, ParentElement as _, SharedString,
    StatefulInteractiveElement as _, Styled as _, div,
};
use koyo_agent::ids::RunId;
use koyo_agent::model::{Delivered, Item, ItemBody, Run};
use koyo_agent::timeline::RowId;

use super::bubble::{Speaker, in_bubble, is_a_paragraph, said, time, timed, under};
use super::rows::{Drawing, beside, markdown};
use super::timeline::GoBackTo;
use crate::pane::tab_button;
use crate::shell::icon;

/// How many lines of a message show until it's opened.
const COLLAPSED_LINES: usize = 8;
/// About how many characters a line of a bubble holds, to tell a long message without laying it
/// out. A guess only says whether "Show more" is offered: it never hides what can't be opened.
const BUBBLE_LINE: usize = 72;

impl Drawing {
    /// The message `item` said, its words drawn by `text`, its bubble pointing at the person with a
    /// `tail`.
    pub(super) fn user(
        &self,
        item: &Item,
        tail: bool,
        text: Option<&Entity<TextViewState>>,
        run: &Run,
        id: &RowId,
        index: usize,
    ) -> Option<Div> {
        let ItemBody::UserMessage(message) = &item.body else {
            return None;
        };
        let p = self.p;
        let inside = p.in_bubble();
        let long = longer_than(&message.text, COLLAPSED_LINES);
        let open = self.open.contains(id);
        let steered = message.delivered == Delivered::Steer;
        let group: SharedString = format!("user-{}", item.id).into();
        let time = time(item.at.as_ref(), inside);
        let words = text.filter(|_| !message.text.is_empty()).map(|text| {
            in_bubble(markdown(TextView::new(text), self.folders()), inside)
                .when(long && !open, |text| text.max_lines(COLLAPSED_LINES))
        });
        let said = said(p.bubble, tail.then_some(Speaker::Person))
            .when(!message.attachments.is_empty(), |said| {
                said.child(self.attached(&item.id.0, &message.attachments))
            });
        let said = match words {
            Some(words) if long => said.child(words).child(
                div()
                    .flex()
                    .items_end()
                    .gap_3()
                    .child(self.show_more(id.clone(), index, open, inside))
                    .children(time.map(gpui_kit::Styled::ml_auto)),
            ),
            Some(words) if is_a_paragraph(&message.text) => said.child(timed(words, time)),
            words => said.children(words).children(time.map(under)),
        };
        Some(
            div()
                .group(group.clone())
                .flex()
                .flex_col()
                .items_end()
                .gap_1()
                .when(steered, |row| {
                    row.child(div().text_xs().text_color(p.muted).child("↷ Steered"))
                })
                .child(
                    div()
                        .flex()
                        .items_end()
                        .justify_end()
                        .gap_1()
                        .w_full()
                        .child(
                            beside(&group)
                                .when(self.can_go_back && !steered, |buttons| {
                                    buttons.child(self.go_back_button(&run.id))
                                })
                                .child(self.copy_button(&item.id)),
                        )
                        .child(said),
                ),
        )
    }

    /// A small button that goes back to the message that started `run`.
    fn go_back_button(&self, run: &RunId) -> impl IntoElement {
        let id = SharedString::from(format!("go-back-{run}"));
        let run = run.clone();
        tab_button(id, self.p)
            .cursor_pointer()
            .tooltip(|window, cx| Tooltip::new("Go back to this message").build(window, cx))
            .child(icon(IconName::Undo2, 12.))
            .on_click(self.on_timeline(move |_, _, cx| cx.emit(GoBackTo(run.clone()))))
    }
}

/// Whether `text` takes more than `lines` lines of a bubble, counting those that wrap.
pub(super) fn longer_than(text: &str, lines: usize) -> bool {
    let took: usize = text
        .lines()
        .map(|line| 1 + line.chars().count() / BUBBLE_LINE)
        .sum();
    took > lines
}

#[cfg(test)]
mod tests {
    use super::{COLLAPSED_LINES, longer_than};

    #[test]
    fn a_message_is_long_past_eight_lines_counting_those_that_wrap() {
        let is_long = |text: &str| longer_than(text, COLLAPSED_LINES);
        assert!(!is_long(&"line\n".repeat(8)));
        assert!(is_long(&"line\n".repeat(9)));
        assert!(is_long(&"word ".repeat(200)));
        assert!(!is_long(&"語".repeat(200)), "characters, not their bytes");
    }
}
