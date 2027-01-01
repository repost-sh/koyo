//! The card's progress: the plan the agent keeps of the chat's task (`docs/chat.md` 5.5), how far
//! it has come, large and in a bar, and its phases, each opening on a click to what it covers and
//! its sub-steps; a click on its title or its head folds it to that head. A step the plan says runs
//! is drawn still while the chat doesn't work, as nothing runs it then, and the card says why.

use chrono::{DateTime, Utc};
use gpui_kit::{
    AnyElement, App, ClickEvent, Context, Div, FontWeight, Hsla, InteractiveElement as _,
    IntoElement as _, ParentElement as _, SharedString, Stateful, StatefulInteractiveElement as _,
    Styled as _, Window, div, px,
};
use koyo_agent::progress::{Plan, PlanPhase, PlanStep, StepStatus};
use koyo_agent::replica::Replica;
use koyo_agent::words::{
    PlanNote, percent, phase_count, plan_count, plan_stale, plan_time, step_time,
};

use super::super::ChatView;
use super::list::{
    self, GAP, Line, MARK, PAD, ROW, Section, THING, UNDER, WORDS, aside, body, clickable,
    folding, footnote, gauge, level, marked, subheadline,
};
use crate::settings::{self, DetailsItem};
use crate::symbol::symbol;
use crate::theme::{Palette, on_mac};
use crate::theme::fonts::ROUNDED;

/// How big a sub-step's mark is; a phase's is as big as a thing's.
const STEP_MARK: f32 = on_mac(14.);
/// How big the share done is said, how tall its line is, and how far over its bar.
const PERCENT: f32 = on_mac(34.);
const PERCENT_LINE: f32 = on_mac(41.);
const HEAD_GAP: f32 = on_mac(8.);

/// The plan the card shows: the chat's, while a person has the card show one.
pub(super) fn shown<'a>(replica: Option<&'a Replica>, cx: &App) -> Option<&'a Plan> {
    let settings = settings::get(cx);
    let on = settings.chat_progress && settings.chat_details.shows(DetailsItem::Progress);
    (replica?.thread.progress.as_ref()).filter(|_| on)
}

/// How far the plan has come, "40%", for the card's controls in the pane's header while the
/// card is down and the plan has work open.
pub(super) fn share(replica: Option<&Replica>, cx: &App) -> Option<SharedString> {
    let plan = shown(replica, cx).filter(|plan| !plan.is_closed())?;
    Some(percent(plan.share()?).into())
}

/// The time the card is drawn at, and whether the chat works then.
#[derive(Clone, Copy)]
struct At {
    now: DateTime<Utc>,
    working: bool,
}

pub(super) fn section(
    view: &ChatView,
    replica: Option<&Replica>,
    p: Palette,
    cx: &Context<ChatView>,
) -> Option<Section> {
    let replica = replica?;
    let plan = shown(Some(replica), cx)?;
    let at = At {
        now: Utc::now(),
        working: replica.work().any(),
    };
    let open = settings::get(cx).chat_details.progress_open;
    let mut lines = vec![Line::new(head(plan, at, p), PAD)];
    if open {
        lines.extend(plan.phases.iter().flat_map(|phase| phase_lines(view, phase, at, p, cx)));
    }
    let title = clickable_title(open, p);
    let foot = open.then(|| foot(plan, replica, at, p)).flatten();
    Some(Section::new(lines).titled(title).foot(foot))
}

/// Opens the section to the plan's phases, or closes it to its head, which settings keep.
fn fold(_: &ClickEvent, _: &mut Window, cx: &mut App) {
    settings::update(cx, |settings| settings.chat_details.progress_open ^= true);
}

/// "Progress", and the chevron that says whether the plan's phases show, which a click changes.
fn clickable_title(open: bool, p: Palette) -> Stateful<Div> {
    list::title("Progress")
        .child(folding(open, p))
        .id("chat-details-progress-title")
        .debug_selector(|| "chat-details-progress-title".into())
        .cursor_pointer()
        .on_click(fold)
}

/// The share of the plan done, large, its phases done and how long the task has gone on, over a
/// bar of the share, green once every phase is over. A click folds the section, as its title's
/// does.
fn head(plan: &Plan, at: At, p: Palette) -> Stateful<Div> {
    let share = plan.share();
    let count = plan_count(plan);
    let says = match plan_time(plan, at.now) {
        Some(time) => format!("{count} · {time}"),
        None => count,
    };
    let percent = div()
        .font_family(ROUNDED)
        .font_weight(FontWeight::SEMIBOLD)
        .text_size(px(PERCENT))
        .line_height(px(PERCENT_LINE))
        .children(share.map(percent));
    let fill = if plan.is_closed() { p.added } else { p.text };
    let head = gauge(percent, says, HEAD_GAP, (share.unwrap_or(0.), fill), p)
        .debug_selector(|| "chat-details-progress".into());
    clickable(head, "chat-details-progress", p).on_click(fold)
}

/// A phase's line and, open, what it covers and its sub-steps under it, which stand with no rule
/// between them, as part of it.
fn phase_lines(
    view: &ChatView,
    phase: &PlanPhase,
    at: At,
    p: Palette,
    cx: &Context<ChatView>,
) -> Vec<Line> {
    let step = &phase.step;
    let folds = !phase.steps.is_empty() || step.detail.is_some();
    let open = folds.then(|| opens(view, step));
    let beside = footnote(took(step, phase_count(phase), at, p));
    let row = stepped(step, THING, beside, at, p)
        .px(px(PAD))
        .py(px(ROW))
        .children(open.map(|open| folding(open, p)));
    let mut lines = vec![Line::new(toggles(row, step, open, p, cx), WORDS)];
    if open == Some(true) {
        lines.extend(step.detail.as_deref().map(|says| {
            Line::new(detail(says, p).pl(px(WORDS)).pr(px(PAD)).py(px(UNDER)), WORDS)
        }));
        lines.extend(phase.steps.iter().map(|part| part_line(view, part, at, p, cx)));
    }
    let last = lines.pop();
    lines.into_iter().map(Line::joined).chain(last).collect()
}

/// A sub-step's line, which opens in place to what it covers.
fn part_line(
    view: &ChatView,
    step: &PlanStep,
    at: At,
    p: Palette,
    cx: &Context<ChatView>,
) -> Line {
    let open = step.detail.as_ref().map(|_| opens(view, step));
    let covers = step.detail.as_deref().filter(|_| open == Some(true));
    let beside = footnote(took(step, None, at, p));
    let row = subheadline(stepped(step, STEP_MARK, beside, at, p))
        .children(open.map(|open| folding(open, p)));
    let line = div()
        .flex()
        .flex_col()
        .gap(px(on_mac(4.)))
        .pl(px(WORDS))
        .pr(px(PAD))
        .py(px(UNDER))
        .child(row)
        .children(covers.map(|says| detail(says, p).pl(px(MARK + GAP))));
    Line::new(toggles(line, step, open, p, cx), WORDS + MARK + GAP)
}

/// Whether a step shows what's under it: as a person last left it, else while it's under way.
fn opens(view: &ChatView, step: &PlanStep) -> bool {
    (view.details.opened_steps.get(&step.id).copied()).unwrap_or(step.status.is_open())
}

/// A phase's `count` of sub-steps done, and how long a step took.
fn took(step: &PlanStep, count: Option<String>, at: At, p: Palette) -> Div {
    div()
        .flex()
        .flex_shrink_0()
        .gap(px(on_mac(8.)))
        .children(count.map(|count| aside(count, p.muted)))
        .children(step_time(step, at.now).map(|took| aside(took, p.muted)))
}

/// A step's mark, its title, whole, wrapping onto the lines it takes, and what's `beside` it.
/// What's under way reads as the text, the rest muted.
fn stepped(step: &PlanStep, size: f32, beside: Div, at: At, p: Palette) -> Div {
    let says = if step.status.is_open() { p.text } else { p.muted };
    let beside = beside.debug_selector(|| format!("chat-details-progress-{}-took", step.id));
    body(div())
        .flex()
        .items_start()
        .gap(px(GAP))
        .child(marked(mark(step, size, at.working, p)))
        .child(level(div().text_color(says).child(step.title.clone()), beside))
}

/// What marks a step of each status. A running one is still while the chat doesn't work, and
/// one waiting on the person is in the colour of what waits for them.
fn mark(step: &PlanStep, size: f32, working: bool, p: Palette) -> AnyElement {
    let (name, color) = match step.status {
        StepStatus::Running if working => {
            return list::working().into_any_element();
        }
        StepStatus::Pending => ("circle", p.muted),
        StepStatus::Running => ("pause.circle", p.muted),
        StepStatus::Done => ("checkmark.circle.fill", p.added),
        StepStatus::Blocked => ("exclamationmark.circle.fill", p.waiting),
        StepStatus::Skipped => ("minus.circle", p.muted),
    };
    symbol(name, size).text_color(color).into_any_element()
}

/// A step's line, which opens and closes what's under it on a click, `open`
/// saying which; one with nothing there is neither.
fn toggles(
    line: Div,
    step: &PlanStep,
    open: Option<bool>,
    p: Palette,
    cx: &Context<ChatView>,
) -> Stateful<Div> {
    let name = format!("chat-details-progress-{}", step.id);
    let line = line.debug_selector(|| name.clone());
    let Some(open) = open else {
        return line.id(SharedString::from(name));
    };
    let id = step.id.clone();
    clickable(line, SharedString::from(name), p).on_click(cx.listener(
        move |view, _: &ClickEvent, _, cx| {
            view.details.opened_steps.insert(id.clone(), !open);
            cx.notify();
        },
    ))
}

/// What a step covers, under its line.
fn detail(says: &str, p: Palette) -> Div {
    footnote(div()).text_color(p.muted).child(says.to_owned())
}

/// What the agent says it's doing while the chat works, and whether the plan has gone quiet; or,
/// while it doesn't and work is open, why nothing runs.
fn foot(plan: &Plan, replica: &Replica, at: At, p: Palette) -> Option<Div> {
    let note = |says: String, color: Hsla, name: &'static str| {
        div().text_color(color).debug_selector(|| name.into()).child(says)
    };
    let said = PlanNote::of(plan, replica).map(|said| {
        let (color, name) = match said {
            PlanNote::Now(_) => (p.muted, "chat-details-progress-now"),
            PlanNote::Waiting => (p.waiting, "chat-details-progress-waiting"),
            PlanNote::Paused => (p.muted, "chat-details-progress-paused"),
        };
        note(said.says(), color, name)
    });
    let stale = (plan_stale(plan, at.now).filter(|_| at.working))
        .map(|stale| note(stale, p.working, "chat-details-progress-stale"));
    let lines: Vec<Div> = said.into_iter().chain(stale).collect();
    (!lines.is_empty()).then(|| div().flex().flex_col().gap(px(on_mac(4.))).children(lines))
}
