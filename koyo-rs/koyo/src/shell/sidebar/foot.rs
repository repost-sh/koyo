//! The sidebar's foot (`docs/layout.md`, `docs/sidebar.md` 7), the phone's bar at the Mac's size
//! (`koyo-swift/KoyoKit/Sources/KoyoKit/Home/HomeBar.swift`), of Liquid Glass `AppKit` draws over
//! the rows' end (`shell/glass.rs`): Settings on a round button at the left; at the right one
//! capsule split in two halves, the Claude accounts' button and a + that starts a worktree, adds
//! a project or makes a space; and between them, in the middle of the sidebar, the spaces' marks on
//! a capsule of their own, while there are two or more to go between. All of it is one line, as
//! high as the glass in the window's top row. The marks stand closer together as there are more of
//! them, and go over the line once they'd reach what's at its sides, so they're always in the
//! middle.
//!
//! Each space is a mark in the text's colour. The space shown stretches into a capsule at full
//! strength; the others are dots, dimmed, brightening while the pointer's on them, which also
//! brings up the space's name on a hover card over its dot. Switching moves both at once: the capsule
//! shrinks back to a dot as the next one grows, its width going a little past and settling, the
//! strength easing, so the eye follows the switch rather than seeing it jump.
//!
//! A space that isn't shown says what its projects would (`docs/activity.md`): a spinner up and
//! right of its mark while something works, a dot of the theme's accent while something in it waits for the
//! person, in the spinner's place, or up and left of the mark while the spinner has that.

use std::time::Duration;

use gpui_kit::base::ElementExt as _;
use gpui_kit::base::motion::{Spring, Transition, spring, transition};
use gpui_kit::component::native_menu::NativeMenu;
use gpui_kit::{
    Action, AnyElement, App, Axis, Bounds, Context, Div, ElementId, InteractiveElement as _,
    IntoElement, MouseButton, MouseDownEvent, ParentElement as _, Pixels, Stateful,
    StatefulInteractiveElement as _, Styled as _, Window, div, px, relative,
};
use koyo_agent::activity::Activity;

use super::hover::Hovered;
use crate::chat::spinner;
use crate::model::Win;
use crate::navigation::OpenSettings;
use crate::pane::dot;
use crate::projects::{AddProject, NewWorktree};
use crate::settings;
use crate::shell::elements::measures;
use crate::shell::glass::{self, Act, Face, IN_TOP_ROW, Part};
use crate::shell::spaces::{NewSpace, space_menu};
use crate::shell::{List, Shell};
use crate::symbol::symbol;
use crate::theme;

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

/// The round buttons, and each half of the capsule, as wide as they're high; the least between
/// the marks' capsule and what's at the line's sides, and between it and the line when it's over
/// it.
const BUTTON: f32 = IN_TOP_ROW;
const APART: f32 = 8.;
/// The glyphs on the buttons: Settings' gear, and the +.
const GEAR: f32 = 15.;
const PLUS: f32 = 14.;
/// The room before the first of the spaces' marks on their capsule and after the last.
const MARKS_SIDE: f32 = 5.;
/// A space's mark: as high as a dot is wide; the space shown is a capsule this wide.
const DOT: f32 = 7.5;
const CAPSULE: f32 = 22.;
/// The room round a mark that takes the pointer, as high as this: a dot's room is square, but
/// for marks that stand closer together to fit the line.
const HIT: f32 = 24.;
/// How far apart two marks are, with their whole room round them and at the closest.
const LOOSE: f32 = HIT - DOT;
const TIGHT: f32 = 4.;
/// How strong a mark is: the space shown, one the pointer's on, and the rest.
const SHOWN: f32 = 1.;
const POINTED: f32 = 0.75;
const RESTING: f32 = 0.4;
/// How a mark changes width: on a spring a little under critical damping, so the capsule goes a
/// hair past and settles back, as the Arc browser's does, and keeps its speed if the space changes
/// again mid-way. It's at rest within a hundredth of a point of its width, far under what a
/// screen's pixel shows, so no frame is drawn for motion no one could see.
const STRETCH: Spring = Spring::new(Duration::from_millis(300))
    .with_damping(0.65)
    .with_epsilon(0.01);
/// How long a mark takes to change strength.
const FADE: Duration = Duration::from_millis(220);
/// The dot by a mark whose space has something waiting for the person: smaller than a row's,
/// as the mark is.
const PILL: f32 = 5.;
/// Where that dot is: from the mark's middle across to the right, and from the top of its room down.
const PILL_AT: (f32, f32) = (2.5, 3.5);
/// The spinner by a mark whose space has something at work: where the dot would be, their
/// middles one, and half as wide again, so its ring reads at that size.
const RING: f32 = PILL * 1.5;

/// How far apart the marks of `count` spaces stand on a line `wide` wide whose wider side holds
/// `side`, their capsule in its middle: none when it would come closer than [`APART`] to it.
fn along_the_line(count: usize, wide: f32, side: f32) -> Option<f32> {
    let room = wide - 2. * (side + APART);
    #[expect(clippy::cast_precision_loss, reason = "a handful of spaces")]
    let count = count as f32;
    let marks = 2. * MARKS_SIDE + CAPSULE + (count - 1.) * DOT;
    let apart = ((room - marks) / count).min(LOOSE);
    (apart >= TIGHT).then_some(apart)
}

/// The foot, `sidebar-foot` to a test, `wide` wide: Settings at the left of its line, the capsule
/// of the accounts' button and the + at the right, and the spaces' marks in the middle while there
/// are two or more: clear of the capsule, as wide as it was last drawn, its accounts' gauges being
/// as many as there are providers, and over the line where they don't fit it. In a window of its
/// own a project was torn off into, it has neither the marks nor the +, which are the main
/// window's.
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
    let side = window.use_keyed_state("sidebar-foot-side", cx, |_, _| px(BUTTON));
    let spaces = if main {
        settings::get(cx).spaces.len()
    } else {
        0
    };
    let apart = along_the_line(spaces, wide, side.read(cx).as_f32());
    let marks = (spaces > 1).then(|| marks(shell, apart.unwrap_or(LOOSE), window, cx));
    let (between, over) = if apart.is_some() {
        (marks, None)
    } else {
        (None, marks)
    };
    let capsule = (!halves.is_empty())
        .then(|| glass::shape("sidebar-foot-capsule", BUTTON, halves, 1., window, cx));
    let end = || div().flex_1().min_w_0().flex();
    let wide = |capsule: Option<&Bounds<Pixels>>| capsule.map_or(px(BUTTON), |at| at.size.width);
    let row = div()
        .h(px(BUTTON))
        .flex()
        .items_center()
        .child(end().child(settings))
        .children(between)
        .child(
            end()
                .justify_end()
                .children(capsule)
                .on_children_prepainted(measures(side, wide)),
        );
    div()
        .debug_selector(|| "sidebar-foot".to_owned())
        .flex_shrink_0()
        .flex()
        .flex_col()
        .gap(px(APART))
        .text_color(theme::palette(cx).text)
        .children(over.map(|marks| div().flex().justify_center().child(marks)))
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

/// The spaces' marks on their capsule of glass, `apart` from each other.
fn marks(shell: &Shell, apart: f32, window: &mut Window, cx: &mut Context<Shell>) -> Stateful<Div> {
    let settings = settings::get(cx);
    let shown = settings.space;
    let spaces: Vec<u64> = settings.spaces.iter().map(|space| space.id).collect();
    let marks: Vec<(u64, AnyElement)> = (spaces.into_iter().enumerate())
        .map(|(index, id)| {
            let state = (index == shown, shell.sidebar_hover.on == Some(Hovered::Space(id)));
            let activity = if index == shown {
                Activity::default()
            } else {
                shell.shared.read(cx).space_activity(index, cx)
            };
            let note = shell.sidebar_hover.noting(Hovered::Space(id));
            let mark = mark(shell, (index, id, apart), state, activity, note, window, cx);
            (id, mark.into_any_element())
        })
        .collect();
    let row = div()
        .px(px(MARKS_SIDE))
        .child(super::mark_drag::row(shell, marks, cx));
    let marks = vec![Part::drawn(row).named("sidebar-foot-marks")];
    glass::shape("sidebar-foot-marks", BUTTON, marks, 1., window, cx)
}

/// What the mark of the space at `index`, known by `id`, says of its `activity`
/// (`docs/sidebar.md` 4): the spinner up and right of the mark's middle, and the dot there too, or
/// as far left of it while the spinner's there. They're laid over the mark, taking no room, so
/// nothing moves as they come and go. They show only by a mark that's `a_dot`: on a space just
/// left, once the capsule has shrunk back.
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

/// `sign`, `wide` wide, over a space's mark, its middle that of a dot `across` from the mark's.
fn placed(sign: Div, wide: f32, across: f32) -> Div {
    let out = (wide - PILL) / 2.;
    div()
        .absolute()
        .top(px(PILL_AT.1 - out))
        .left(relative(0.5))
        .ml(px(across - out))
        .child(sign)
}

/// The mark of the space at `index`, known by `id` whatever its place, `apart` from the next,
/// `(shown, pointed)` at,
/// moving to what that makes it, with what it says of its space's `activity`; `note` hears where
/// it's drawn, for its name's card. Clicked, it shows its space; right-clicked, it has its
/// space's menu; dragged sideways, it's taken up by the marks' row (`mark_drag.rs`).
fn mark<F: FnOnce(Bounds<Pixels>, &mut Window, &mut App) + 'static>(
    shell: &Shell,
    (index, id, apart): (usize, u64, f32),
    (shown, pointed): (bool, bool),
    activity: Activity,
    note: F,
    window: &mut Window,
    cx: &mut Context<Shell>,
) -> Stateful<Div> {
    let width = spring(
        ElementId::from(("space-mark-width", id)),
        if shown { CAPSULE } else { DOT },
        STRETCH,
        window,
        cx,
    );
    let pills = pills((index, id), activity, width < DOT + 1., window, cx);
    let strength = transition(
        ElementId::from(("space-mark-strength", id)),
        match (shown, pointed) {
            (true, _) => SHOWN,
            (false, true) => POINTED,
            (false, false) => RESTING,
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
        .cursor_pointer()
        .child(
            div()
                .h(px(DOT))
                .w(px(width.max(DOT)))
                .rounded_full()
                .bg(colour)
                .opacity(strength.clamp(0., 1.)),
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
