//! The card's subagents: those working now, each going into its own chat on a click, and those
//! done with behind a line that opens them.

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    ClickEvent, Context, Div, InteractiveElement as _, ParentElement as _, SharedString,
    StatefulInteractiveElement as _, Styled as _, div, px, white,
};
use koyo_agent::model::{Item, ItemStatus, Subagent};
use koyo_agent::replica::Replica;
use koyo_agent::words::{subagent_line, subagent_status};

use super::super::ChatView;
use super::list::{
    self, Line, MARK, PAD, Section, WORDS, clickable, folding, onward, tabular, thing,
};
use crate::providers;
use crate::theme::Palette;

/// What a provider's icon keeps from the edges of its white tile, and how round the tile is, as
/// shares of its size.
const INSET: f32 = 0.14;
const ROUND: f32 = 0.22;

/// The subagents working now, then those done with, behind a line.
pub(super) fn section(
    view: &ChatView,
    replica: Option<&Replica>,
    p: Palette,
    cx: &Context<ChatView>,
) -> Option<Section> {
    let replica = replica?;
    let provider = replica.thread.provider.as_str();
    let (working, done): (Vec<_>, Vec<_>) =
        (replica.subagents()).partition(|(item, _)| item.status.is_open());
    let shown = |(item, agent): &(&Item, &Subagent)| subagent(provider, item, agent, p, cx);
    let mut lines: Vec<Line> = working.iter().map(shown).collect();
    if !done.is_empty() {
        let open = view.details.previous;
        let previous = previous(done.len(), open, p, cx);
        lines.push(previous);
        if open {
            lines.extend(done.iter().map(shown));
        }
    }
    Some(Section::new(lines).titled(list::title("Subagents")))
}

/// The line that opens the subagents done with, or closes them again.
fn previous(count: usize, open: bool, p: Palette, cx: &Context<ChatView>) -> Line {
    let says = div().flex_1().min_w_0().child(format!("Previous agents · {count}"));
    let line = list::line().child(says).child(folding(open, p));
    let line = clickable(line, "chat-details-previous", p).on_click(cx.listener(
        |view, _: &ClickEvent, _, cx| {
            view.details.previous ^= true;
            cx.notify();
        },
    ));
    Line::new(line, PAD).joined()
}

/// A subagent: what it was asked to do, and under it how it's doing and for how long.
fn subagent(
    provider: &str,
    item: &Item,
    agent: &Subagent,
    p: Palette,
    cx: &Context<ChatView>,
) -> Line {
    let status = subagent_line(
        subagent_status(item.status),
        agent.started_at.as_ref(),
        agent.ended_at.as_ref(),
        chrono::Utc::now(),
    );
    let failed = item.status == ItemStatus::Failed;
    let how = tabular(div()).text_color(if failed { p.danger } else { p.muted }).child(status);
    let working = item.status.is_open();
    let id = SharedString::from(format!("chat-details-subagent-{}", item.id));
    let line = thing(tile(provider), agent.description.clone(), Some(how))
        .when(working, |line| line.child(list::working()));
    let Some(thread) = agent.thread_id.clone() else {
        return Line::new(line.id(id), WORDS);
    };
    let line = line.when(!working, |line| line.child(onward(p)));
    let line = clickable(line, id, p).on_click(cx.listener(
        move |view, _: &ClickEvent, window, cx| view.open_subagent(&thread, window, cx),
    ));
    Line::new(line, WORDS)
}

/// The icon of `provider` on a white tile, in the fill it has on a light ground.
fn tile(provider: &str) -> Div {
    div()
        .size(px(MARK))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(MARK * ROUND))
        .bg(white())
        .child(providers::icon_on(provider, MARK * (1. - 2. * INSET), false))
}
