//! The sidebar's foot (`docs/layout.md`, `docs/sidebar.md` 7), the phone's bar at the Mac's size
//! (`koyo-swift/KoyoKit/Sources/KoyoKit/Home/HomeBar.swift`), of Liquid Glass `AppKit` draws over
//! the rows' end (`shell/glass.rs`): Settings on a round button at the left; at the right one
//! fixed-width capsule split in two halves, the usage icon button and a + that starts a worktree,
//! adds a project or makes a space; and between them, always on the same line, the spaces'
//! sliding dot carousel while there are two or more spaces to go between.
//!
//! Each visible space is a mark in the text's colour. The space shown stretches into a capsule at
//! full strength; the others are dots, dimmed, brightening while the pointer's on them, which also
//! brings up the space's name on a hover card over its dot. When more spaces exist than fit in the
//! available room, the carousel displays a sliding window centered on the shown space with smaller,
//! softer peek dots on the edges that indicate hidden spaces (carrying aggregated off-screen
//! activity). Scrolling over the carousel steps smoothly through spaces.

use std::ops::Range;
use std::time::Duration;

use gpui_kit::base::ElementExt as _;
use gpui_kit::base::motion::{Spring, Transition, spring, transition};
use gpui_kit::component::native_menu::NativeMenu;
use gpui_kit::{
    Action, AnyElement, App, Axis, Bounds, Context, Div, ElementId, InteractiveElement as _,
    IntoElement, MouseButton, MouseDownEvent, ParentElement as _, Pixels, ScrollDelta,
    ScrollEvent, Stateful, StatefulInteractiveElement as _, Styled as _, Window, div, px,
    relative,
};
use koyo_agent::activity::Activity;

use super::hover::Hovered;
use crate::chat::spinner;
use crate::model::Win;
use crate::navigation::OpenSettings;
use crate::pane::dot;
use crate::projects::{AddProject, NewWorktree};
use crate::settings;
use crate::shell::glass::{self, Act, Face, Part};
use crate::shell::spaces::{NewSpace, space_menu};
use crate::shell::{List, Shell};
use crate::symbol::symbol;
use crate::theme::{self, on_mac};

/// What the + makes, and the menu bar's File menu with it (`crate::bar`): a worktree, a
/// project, a space, each as its command is named. A project is added from a folder on this
/// machine alone (`docs/hosts.md` H1).
pub fn new_commands() -> [(&'static str, Box<dyn Action>); 3] {
    [
        ("New Worktree", Box::new(NewWorktree)),
        ("New Project", Box::new(AddProject)),
        ("New Space", Box::new(NewSpace)),
    ]
}

const BUTTON: f32 = on_mac(39.);
const APART: f32 = on_mac(10.);
const GEAR: f32 = on_mac(18.);
const PLUS: f32 = on_mac(17.);
const MARKS_SIDE: f32 = on_mac(6.);
const DOT: f32 = on_mac(9.3);
const PEEK_DOT: f32 = on_mac(6.2);
const CAPSULE: f32 = on_mac(26.7);
const HIT: f32 = on_mac(29.3);
const LOOSE: f32 = HIT - DOT;
const TIGHT: f32 = on_mac(5.3);
const SHOWN: f32 = 1.;
const POINTED: f32 = 0.75;
const RESTING: f32 = 0.4;
const PEEK: f32 = 0.24;
const STRETCH: Spring = Spring::new(Duration::from_millis(300))
    .with_damping(0.65)
    .with_epsilon(0.01);
const FADE: Duration = Duration::from_millis(220);
const PILL: f32 = on_mac(6.7);
const PILL_AT: (f32, f32) = (on_mac(3.), on_mac(4.2));
const RING: f32 = on_mac(10.);

/// Visible slice and spacing of the spaces carousel along a foot bar of a given width.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct CarouselLayout {
    pub(super) visible: Range<usize>,
    pub(super) has_before: bool,
    pub(super) has_after: bool,
    pub(super) apart: f32,
    pub(super) centered: bool,
}

/// How many marks `room` holds of `count`, and how far apart: by whole points, as half of that
/// goes on each side of a mark, and less than half a point is rounded up as it's drawn.
fn fit_slots(room: f32, count: usize) -> Option<(usize, f32)> {
    let overhead = 2. * MARKS_SIDE + CAPSULE - DOT;
    let step = DOT + TIGHT;
    if room < overhead + step {
        return None;
    }
    #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "positive bounded slot count")]
    let max_fit = ((room - overhead) / step).floor() as usize;
    let slots = max_fit.clamp(1, count);
    #[expect(clippy::cast_precision_loss, reason = "small visible dot count")]
    let slots_f = slots as f32;
    let drawn = 2. * MARKS_SIDE + CAPSULE + (slots_f - 1.) * DOT;
    let apart = ((room - drawn) / slots_f).clamp(TIGHT, LOOSE).floor();
    Some((slots, apart))
}

/// Computes the inline carousel window centered around `shown` for `count` spaces on a foot `wide`
/// wide with a right capsule `right_side` wide. Keeps the carousel dead-center whenever symmetric
/// room fits at least `min(count, 3)` slots, else centers it cleanly in the gap between Settings
/// and the right capsule so it always stays on one line.
pub(super) fn carousel_layout(
    count: usize,
    shown: usize,
    wide: f32,
    right_side: f32,
) -> CarouselLayout {
    let desired_min = count.min(3);
    let centered_room = wide - 2. * (right_side + APART);
    let gap_room = (wide - BUTTON - right_side - 2. * APART).max(0.);
    let (slots, apart, centered) = match fit_slots(centered_room, count) {
        Some((slots, apart)) if slots >= desired_min => (slots, apart, true),
        _ => match fit_slots(gap_room, count) {
            Some((slots, apart)) => (slots, apart, false),
            None => (1.min(count), TIGHT, false),
        },
    };
    let clamped_shown = shown.min(count.saturating_sub(1));
    let (start, end) = if count <= slots {
        (0, count)
    } else {
        let start = clamped_shown
            .saturating_sub(slots / 2)
            .min(count.saturating_sub(slots));
        (start, start + slots)
    };
    CarouselLayout {
        visible: start..end,
        has_before: start > 0,
        has_after: end < count,
        apart,
        centered,
    }
}

/// The foot, `sidebar-foot` to a test, `wide` wide: Settings at the left, the fixed-width capsule
/// of the usage button and `+` at the right, and the spaces carousel inline between them while
/// there are two or more spaces.
pub fn bar(
    shell: &Shell,
    wide: f32,
    window: &mut Window,
    cx: &mut Context<Shell>,
) -> impl IntoElement {
    let main = shell.win == Win::Main;
    let settings = Part::button(
        BUTTON,
        Face::symbol(&symbol("gear", GEAR)),
        Act::dispatch("Settings", OpenSettings),
    );
    let settings = vec![settings.named("sidebar-foot-settings")];
    let settings = glass::shape("sidebar-foot-settings-glass", BUTTON, settings, 1., window, cx);
    let (button, tip) = shell.accounts_button.clone();
    let accounts = button.map(|face| {
        let press = |_: Bounds<Pixels>, window: &mut Window, cx: &mut App| {
            crate::accounts::toggle_panel(window, cx);
        };
        let act = Act::on_press(tip, press);
        Part::button(BUTTON, Face::Drawn(face.into_any_element()), act).named("accounts-button")
    });
    let plus = main.then(|| plus(cx));
    let halves: Vec<Part> = accounts.into_iter().chain(plus).collect();
    let right_side = if halves.len() >= 2 { 2. * BUTTON } else { BUTTON };
    let (spaces, shown) = if main {
        let cfg = settings::get(cx);
        (cfg.spaces.len(), cfg.space)
    } else {
        (0, 0)
    };
    let layout = (spaces > 1).then(|| carousel_layout(spaces, shown, wide, right_side));
    let carousel = layout.as_ref().map(|layout| marks(shell, layout, window, cx));
    let capsule = (!halves.is_empty())
        .then(|| glass::shape("sidebar-foot-capsule", BUTTON, halves, 1., window, cx));
    let base = div().h(px(BUTTON)).flex().items_center();
    let row = if layout.as_ref().is_none_or(|l| l.centered) {
        let end = || div().flex_1().min_w_0().flex();
        base.child(end().child(settings))
            .children(carousel)
            .child(end().justify_end().children(capsule))
    } else {
        base.gap(px(APART))
            .child(settings)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .justify_center()
                    .children(carousel),
            )
            .child(div().flex_shrink_0().flex().justify_end().children(capsule))
    };
    div()
        .debug_selector(|| "sidebar-foot".to_owned())
        .flex_shrink_0()
        .text_color(theme::palette(cx).text)
        .child(row)
}

/// The + on the capsule's right half: pressed, the menu of what it makes, under it.
fn plus(cx: &App) -> Part {
    let no_project = settings::get(cx)
        .shown_space()
        .is_none_or(|space| space.projects.is_empty());
    let press = move |at: Bounds<Pixels>, window: &mut Window, cx: &mut App| {
        let [worktree, project, space] = new_commands();
        NativeMenu::new()
            .menu_with_disabled(worktree.0, no_project, worktree.1)
            .menu(project.0, project.1)
            .menu(space.0, space.1)
            .show(at.bottom_left(), window, cx);
    };
    let act = Act::on_press("New", press);
    Part::button(BUTTON, Face::symbol(&symbol("plus", PLUS)), act).named("sidebar-foot-plus")
}

/// The spaces' marks on their glass carousel capsule, scrolling smoothly across spaces.
fn marks(
    shell: &Shell,
    layout: &CarouselLayout,
    window: &mut Window,
    cx: &mut Context<Shell>,
) -> Stateful<Div> {
    let cfg = settings::get(cx);
    let shown = cfg.space;
    let total = cfg.spaces.len();
    let spaces: Vec<u64> = cfg.spaces.iter().map(|space| space.id).collect();
    let visible_marks: Vec<(u64, AnyElement)> = layout
        .visible
        .clone()
        .filter_map(|index| {
            let id = *spaces.get(index)?;
            let is_shown = index == shown;
            let peek_left = layout.has_before && index == layout.visible.start;
            let peek_right = layout.has_after && index + 1 == layout.visible.end;
            let peek = !is_shown && (peek_left || peek_right);
            let activity = if is_shown {
                Activity::default()
            } else if peek_left {
                let shared = shell.shared.read(cx);
                (0..=index).map(|i| shared.space_activity(i, cx)).sum()
            } else if peek_right {
                let shared = shell.shared.read(cx);
                (index..total).map(|i| shared.space_activity(i, cx)).sum()
            } else {
                shell.shared.read(cx).space_activity(index, cx)
            };
            let pointed = shell.sidebar_hover.on == Some(Hovered::Space(id));
            let note = shell.sidebar_hover.noting(Hovered::Space(id));
            let item = mark(
                shell,
                (index, id, layout.apart),
                (is_shown, pointed, peek),
                activity,
                note,
                window,
                cx,
            );
            Some((id, item.into_any_element()))
        })
        .collect();
    let row = div()
        .px(px(MARKS_SIDE))
        .on_scroll(cx.listener(|this, event: &ScrollEvent, _, cx| {
            if this.swipe.is_settling() {
                return;
            }
            let (dx, dy) = match event.delta {
                ScrollDelta::Pixels(px_delta) => (px_delta.x.as_f32(), px_delta.y.as_f32()),
                ScrollDelta::Lines(line_delta) => (line_delta.x, line_delta.y),
            };
            let delta = if dx.abs() >= dy.abs() { dx } else { dy };
            if delta.abs() >= 0.5 && settings::get(cx).spaces.len() >= 2 {
                this.step_space(if delta < 0. { 1 } else { -1 }, cx);
            }
        }))
        .child(super::mark_drag::row(shell, layout.visible.start, visible_marks, cx));
    let parts = vec![Part::drawn(row).named("sidebar-foot-marks")];
    glass::shape("sidebar-foot-marks", BUTTON, parts, 1., window, cx)
}

fn pills(
    (index, id): (usize, u64),
    activity: Activity,
    a_dot: bool,
    window: &mut Window,
    cx: &mut App,
) -> [Option<AnyElement>; 2] {
    let waits = activity.attention.is_some() && a_dot;
    let fade = transition(
        ElementId::from(("space-mark-pill", id)),
        if waits { 1. } else { 0. },
        Transition::new(FADE),
        window,
        cx,
    );
    let pace = activity.work.pace().filter(|_| a_dot);
    let spins = pace.map(|pace| {
        let ring = spinner(format!("space-{id}").into(), (RING, pace), cx);
        let name = move || format!("space-mark-spinner-{index}");
        placed(ring, RING, PILL_AT.0).debug_selector(name).into_any_element()
    });
    let dots = waits.then(|| {
        let dot = dot(theme::palette(cx).waiting).size(px(PILL)).opacity(fade.clamp(0., 1.));
        let across = if spins.is_some() { -PILL_AT.0 - PILL } else { PILL_AT.0 };
        let name = move || format!("space-mark-dot-{index}");
        placed(dot, PILL, across).debug_selector(name).into_any_element()
    });
    [dots, spins]
}

fn placed(sign: Div, wide: f32, across: f32) -> Div {
    let out = (wide - PILL) / 2.;
    div()
        .absolute()
        .top(px(PILL_AT.1 - out))
        .left(relative(0.5))
        .ml(px(across - out))
        .child(sign)
}

fn mark<F: FnOnce(Bounds<Pixels>, &mut Window, &mut App) + 'static>(
    shell: &Shell,
    (index, id, apart): (usize, u64, f32),
    (shown, pointed, peek): (bool, bool, bool),
    activity: Activity,
    note: F,
    window: &mut Window,
    cx: &mut Context<Shell>,
) -> Stateful<Div> {
    let target_size = if peek { PEEK_DOT } else { DOT };
    let target_width = if shown { CAPSULE } else { target_size };
    let width = spring(
        ElementId::from(("space-mark-width", id)),
        target_width,
        STRETCH,
        window,
        cx,
    );
    let height = spring(
        ElementId::from(("space-mark-height", id)),
        target_size,
        STRETCH,
        window,
        cx,
    );
    let pills = pills((index, id), activity, width < DOT + 1., window, cx);
    let strength = transition(
        ElementId::from(("space-mark-strength", id)),
        match (shown, pointed, peek) {
            (true, _, _) => SHOWN,
            (false, true, _) => POINTED,
            (false, false, true) => PEEK,
            (false, false, false) => RESTING,
        },
        Transition::new(FADE),
        window,
        cx,
    );
    let colour = theme::palette(cx).text;
    let mark = div()
        .id(("space-mark", id))
        .debug_selector(move || format!("space-mark-{index}"))
        .relative()
        .h(px(HIT))
        .px(px(apart / 2.))
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .child(
            div()
                .w(px(if shown { width.max(DOT) } else { DOT }))
                .flex()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .h(px(height.max(PEEK_DOT)))
                        .w(px(width.max(PEEK_DOT)))
                        .rounded_full()
                        .bg(colour)
                        .opacity(strength.clamp(0., 1.)),
                ),
        )
        .children(pills.into_iter().flatten())
        .on_prepaint(note)
        .on_hover(cx.listener(move |this, hovered: &bool, window, cx| {
            this.hover(Hovered::Space(id), *hovered, window, cx);
        }))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, _, _, cx| {
                this.press_hovered(cx);
                if this.shared.read(cx).workspace.shown_in_every_space() {
                    cx.stop_propagation();
                }
            }),
        )
        .on_mouse_down(MouseButton::Right, move |event: &MouseDownEvent, window, cx| {
            cx.stop_propagation();
            space_menu(id, cx).show(event.position, window, cx);
        })
        .on_click(cx.listener(move |this, _, _, cx| {
            if let Some(index) = settings::get(cx).space_index(id) {
                this.slide_to_space(index, cx);
            }
        }));
    shell.mark_hand.lift(mark, (List::Spaces, id, index), Axis::Horizontal)
}
