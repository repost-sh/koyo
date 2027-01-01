//! The card's swarm: its title, how many of it work and how much it has posted, opening the Swarm
//! Board overlay on a click.

use gpui_kit::{
    ClickEvent, Context, IntoElement as _, ParentElement as _, StatefulInteractiveElement as _,
    Styled as _, div,
};
use koyo_agent::replica::Replica;
use koyo_agent::swarm::SwarmMemberState;
use koyo_agent::words::swarm_line;

use super::super::ChatView;
use super::list::{self, Line, Section, THING, WORDS, working, clickable, onward, thing};
use crate::chat::view::swarm::count_state;
use crate::symbol::symbol;
use crate::theme::Palette;

pub(super) fn section(
    replica: Option<&Replica>,
    p: Palette,
    cx: &Context<ChatView>,
) -> Option<Section> {
    let swarm = replica?.thread.swarm.as_ref()?;
    let at_work = count_state(swarm, SwarmMemberState::Working);
    let title = if swarm.title.is_empty() { "Swarm Board".to_owned() } else { swarm.title.clone() };
    let mark = symbol("person.3.sequence.fill", THING).text_color(p.accent);
    let how = div().text_color(p.muted).child(swarm_line(swarm));
    let end = if at_work > 0 {
        working().into_any_element()
    } else {
        onward(p).into_any_element()
    };
    let line = clickable(thing(mark, title, Some(how)).child(end), "chat-details-swarm", p)
        .on_click(cx.listener(|view, _: &ClickEvent, window, cx| view.toggle_swarm(window, cx)));
    Some(Section::new(vec![Line::new(line, WORDS)]).titled(list::title("Swarm")))
}
