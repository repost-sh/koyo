//! The chat details card's Swarm summary row: shows the swarm title and live worker count,
//! opening the Swarm Board overlay on click.

use gpui_kit::assets::IconName;
use gpui_kit::{
    ClickEvent, Context, Div, ParentElement as _, StatefulInteractiveElement as _, Styled as _, div,
};
use koyo_agent::replica::Replica;
use koyo_agent::swarm::SwarmMemberState;

use super::super::ChatView;
use super::{clickable, meta, row};
use crate::chat::view::swarm::count_state;
use crate::shell::cut_to_fit;
use crate::theme::Palette;

pub(super) fn section(
    replica: Option<&Replica>,
    p: Palette,
    cx: &Context<ChatView>,
) -> Option<Div> {
    let swarm = replica?.thread.swarm.as_ref()?;
    let working = count_state(swarm, SwarmMemberState::Working);
    let waiting = count_state(swarm, SwarmMemberState::Waiting);
    let badge = if working > 0 {
        format!("{working} active")
    } else {
        format!("{waiting} waiting")
    };
    let line = row(IconName::Bot, p)
        .child(cut_to_fit(swarm.title.clone()).flex_1().min_w_0())
        .child(meta(badge, if working > 0 { p.added } else { p.muted }));
    Some(div().child(clickable(line, "chat-details-swarm", p).on_click(cx.listener(
        |view, _: &ClickEvent, window, cx| {
            view.toggle_swarm(window, cx);
        },
    ))))
}
