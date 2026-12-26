//! What the agent answered, as the timeline shows it (`docs/chat.md` 5.3): a quiet bubble of
//! markdown across from the person's, as wide as its words for a paragraph and as the column for
//! more, the pictures it shows and when it was said in it, which says what it ran on under the
//! pointer, and as that passes, a button beside it that copies it.

use gpui_kit::component::text::{TextView, TextViewState};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::{
    Div, Entity, InteractiveElement as _, IntoElement as _, ParentElement as _, SharedString,
    StatefulInteractiveElement as _, Styled as _, div,
};
use koyo_agent::model::{Item, ItemBody};

use super::bubble::{Speaker, is_a_paragraph, said, time, timed, under};
use super::rows::{Drawing, beside, markdown};

impl Drawing {
    /// The answer `item`, its words drawn by `text`, its bubble pointing at the agent with a `tail`;
    /// `ran_on` says what the last of a run ran on.
    pub(super) fn answer(
        &self,
        item: &Item,
        tail: bool,
        text: &Entity<TextViewState>,
        ran_on: Option<String>,
    ) -> Div {
        let p = self.p;
        let group: SharedString = format!("answer-{}", item.id).into();
        let words = markdown(TextView::new(text), self.folders());
        let bubble = said(p.answer, tail.then_some(Speaker::Agent)).max_w_full().min_w_0();
        let time = time(item.at.as_ref(), p).map(|time| match ran_on {
            Some(ran_on) => (time.id(SharedString::from(format!("ran-on-{}", item.id))))
                .tooltip(move |window, cx| Tooltip::new(ran_on.clone()).build(window, cx))
                .into_any_element(),
            None => time.into_any_element(),
        });
        let pictures = self.answer_pictures(item);
        let short = matches!(&item.body, ItemBody::AssistantText(said) if is_a_paragraph(&said.text));
        let bubble = if pictures.is_none() && short {
            bubble.child(timed(words, time))
        } else {
            bubble.flex_1().child(words).children(pictures).children(time.map(under))
        };
        div()
            .group(group.clone())
            .flex()
            .items_end()
            .gap_1()
            .child(bubble)
            .child(beside(&group).child(self.copy_button(&item.id)))
    }
}
