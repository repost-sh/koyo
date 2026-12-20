//! A branch's tabs as rows under its row while the tabs are in the sidebar (`docs/layout.md`,
//! Sidebar), on a card as the phone has a worktree's sessions
//! (`koyo-swift/KoyoKit/Sources/KoyoKit/Home/WorktreeSection.swift`), and the rows the unpinned
//! pages and the pinned pages' tiles share with them. A row is the apps' session row at the
//! Mac's size: its badge (`badge.rs`), its title as large as their titles, and at its end what
//! goes on in it (`docs/activity.md`), or a chevron while there's nothing to say
//! (`SessionRow.swift`). On the card a hairline runs between the rows from where their titles
//! start, and the one shown is lit edge to edge in the pill's shade, clipped to the card's
//! corners.

use std::rc::Rc;

use gpui_kit::base::motion::{Transition, transition};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, Axis, Context, Div, ElementId, InteractiveElement as _, IntoElement,
    ParentElement as _, Stateful, StatefulInteractiveElement as _, Styled as _, Window, div, px,
};
use koyo_agent::activity::Activity;

use super::pinned::takes_pins;
use super::{INSET, Look, badge, shown_on_hover};
use crate::shell::noted;
use crate::chat::Sign;
use crate::checklist::Line;
use crate::model::{PaneKind, Spot, Tab};
use crate::pane::{ROW_BUTTON, ROW_GLYPH, row_sized, tab_button};
use crate::hosts::Hosts;
use crate::shell::elements::pane_close_button;
use crate::shell::{
    Face, MOTION, Shell, cut_to_fit, row_shape, tab_area, tab_close_button, tab_list, tab_row,
    title_with_end,
};
use crate::symbol::{Weight, symbol};
use crate::theme;

/// A tab's row, and an unpinned page's.
const ROW: f32 = 43.;
/// Between a branch's tabs' rows, and between the unpinned pages'.
pub(super) const GAP: f32 = 0.;
/// Between a worktree's header and its tabs' rows under it.
const UNDER_HEADER: f32 = 5.;
/// Between a row's badge and its title.
const BADGE_GAP: f32 = 7.5;
/// A row's title, as large as the apps' titles are.
const TITLE: f32 = 14.;
/// The tabs' icons where they show alone: a pinned page's tile.
pub(super) const TAB_ICON: f32 = 14.;
/// How far in from a row's end what's there sits, in a place as wide as a row's button: a tab's ×
/// or what it says, a branch's, a project's New worktree button (`end_place`).
pub(super) const ROW_END: f32 = 16.5;
/// The card a worktree's rows are on: how round its corners are, and how wide and how strong the
/// hairline round it is, the Mac's size of the phone's.
const CARD_ROUNDED: f32 = 21.;
const CARD_EDGE: f32 = 0.5;
const CARD_EDGE_STRENGTH: f32 = 0.5;
/// The hairline between the card's rows: how thick, and how far short of the card's end it
/// stops, as far as a row's end is in; it starts where the titles do.
const BETWEEN: f32 = 0.5;
const BETWEEN_END: f32 = 16.5;
/// The chevron a row ends with while there's nothing to say of it.
pub(super) const CHEVRON: f32 = 10.5;

/// A row in the sidebar: a tab's, an unpinned page's. A row's shape (`row_shape`), taller and
/// rounder, its badge first (`badge.rs`), its title after, in the apps' size.
pub(super) fn sidebar_row(id: impl Into<ElementId>) -> Stateful<Div> {
    row_shape(id)
        .h(px(ROW))
        .pl(px(INSET))
        .gap(px(BADGE_GAP))
        .rounded(px(super::ROUNDED))
        .text_size(px(TITLE))
        .cursor_pointer()
}

/// The tabs of the branch `unit` at `at`, as `(project, branch)` and known by `key` as it moves,
/// as rows under its row while the tabs are in the sidebar (`docs/layout.md`), what's in each a step further in than in the branch's (`inset`), the tab
/// `shown` a pill: sliding closed as they're collapsed and open as they're brought back. None
/// while they're collapsed or it has no tab. Right-clicked where nothing has a menu of its own,
/// they open the tab area's.
pub(super) fn branch_tabs(
    shell: &Shell,
    (project_index, branch_index, key): (usize, usize, u64),
    (shown, look): (Option<(usize, usize, usize)>, Look),
    window: &mut Window,
    cx: &mut Context<Shell>,
) -> Option<Div> {
    let (collapsed, listed) = {
        let workspace = &shell.shared.read(cx).workspace;
        let unit = &workspace.projects[project_index].branches[branch_index];
        let lists = |tab: &usize| {
            workspace.shows(shell.win, Spot::Checkout(project_index, branch_index, *tab))
                && !unit.tabs()[*tab].panes().iter().all(|pane| pane.kind() == PaneKind::Launcher)
        };
        let listed: Rc<[usize]> = (0..unit.tabs().len()).filter(lists).collect();
        (unit.is_collapsed(), listed)
    };
    let none = listed.is_empty();
    let target = if collapsed { 0. } else { 1. };
    let id = ElementId::from(("sidebar-branch-open", key));
    let open = transition(id, target, Transition::new(MOTION), window, cx);
    if open == 0. || none {
        return None;
    }
    let activities: Vec<(u64, Activity)> = {
        let shared = shell.shared.read(cx);
        let unit = &shared.workspace.projects[project_index].branches[branch_index];
        (listed.iter())
            .map(|&tab| &unit.tabs()[tab])
            .map(|tab| (tab.first().id, shared.tab_activity(tab, cx)))
            .collect()
    };
    let says: Vec<Option<Sign>> = (activities.into_iter())
        .map(|(first, activity)| sign(activity, || format!("sidebar-tab-{first}"), look, cx))
        .collect();
    let workspace = &shell.shared.read(cx).workspace;
    let unit = &workspace.projects[project_index].branches[branch_index];
    let link = Hosts::global(cx).on_row(&unit.host).link;
    let picked = (listed.iter())
        .position(|&tab_index| shown == Some((project_index, branch_index, tab_index)));
    let rows: Vec<_> = (listed.iter().zip(says).enumerate())
        .map(|(place, (&tab_index, says))| {
            let (at, tab) = (
                (project_index, branch_index, tab_index),
                &unit.tabs()[tab_index],
            );
            let active = shown == Some(at);
            let torn = shell.tab_hand.torn() == Some(tab.first().id);
            let holder = unit.held(tab_index).unwrap_or_default();
            let (key, row) = if holder == shell.win && !torn {
                tab_row_of(shell, (at, tab, link.as_ref()), (says, active), look, cx)
            } else {
                let restores = workspace.comes_back_to(shell.win, holder);
                away_row((at, tab, link.as_ref()), (active, restores), look, cx)
            };
            let row = div().relative().child(row);
            let lined = place > 0 && picked != Some(place) && picked != Some(place - 1);
            let row = row.when(lined, |row| row.child(between(look)));
            (key, row.into_any_element())
        })
        .collect();
    let list = ((project_index, branch_index), Axis::Vertical);
    let height = UNDER_HEADER + listed.len() as f32 * ROW;
    let tabs = tab_list(&shell.tab_hand, list, (rows, listed), px(0.), look.p, cx);
    let sliding = div()
        .flex_shrink_0()
        .overflow_hidden()
        .when(open < 1., |sliding| sliding.h(px(height * open)))
        .child(div().pt(px(UNDER_HEADER)).child(card(tabs, look)));
    Some(tab_area(sliding))
}

/// `rows` on the card a worktree's are on, as the phone's: its fill, its corners round, clipping
/// the row lit in them, and the faint hairline round it, drawn over its edge, taking no room.
fn card(rows: impl IntoElement, look: Look) -> Div {
    let edge = div()
        .absolute()
        .inset_0()
        .rounded(px(CARD_ROUNDED))
        .border(px(CARD_EDGE))
        .border_color(look.hairline.opacity(CARD_EDGE_STRENGTH));
    div()
        .debug_selector(|| "sidebar-worktree-card".to_owned())
        .relative()
        .rounded(px(CARD_ROUNDED))
        .bg(look.card)
        .overflow_hidden()
        .child(rows)
        .child(edge)
}

/// The hairline over a card's row that has another over it, from where its title starts to a
/// row's end in from the card's end; none beside the row lit, as an iOS list has none by the row
/// picked in it.
fn between(look: Look) -> Div {
    div()
        .absolute()
        .top_0()
        .left(px(INSET + badge::WIDTH + BADGE_GAP))
        .right(px(BETWEEN_END))
        .h(px(BETWEEN))
        .bg(look.hairline)
}

/// A row of a worktree's card: a sidebar row, square, as the card rounds the rows at its ends.
fn card_row(id: impl Into<ElementId>) -> Stateful<Div> {
    sidebar_row(id).rounded(px(0.))
}

/// The chevron at the end of a card's row while there's nothing to say of what it shows, as the
/// phone's session row has.
fn chevron(look: Look) -> impl IntoElement {
    symbol("chevron.right", CHEVRON)
        .weight(Weight::Semibold)
        .text_color(look.chevron)
}

/// The tab `tab` at `at`, saying `link` after its title (`Face::of`), as its row in the sidebar,
/// its title alone: the one shown (`active`) a pill, the others tinted while hovered, and at its
/// end how it's doing (`sign`), or its × while it's hovered, or shown with nothing to say; a
/// split's says it after its panes, whose own × are theirs. A pinned page's tile let go on it is unpinned there.
fn tab_row_of(
    shell: &Shell,
    (at, tab, link): ((usize, usize, usize), &Tab, Option<&Line>),
    (says, active): (Option<Sign>, bool),
    look: Look,
    cx: &Context<Shell>,
) -> (u64, AnyElement) {
    let p = look.p;
    let (project_index, branch_index, tab_index) = at;
    let first = tab.first().id;
    let row = card_row(("sidebar-tab", branch_index * 100 + tab_index)).group("sidebar-tab");
    let row = Shell::tab_press(look.lit(row, active).pr(px(ROW_END)), at, cx);
    let row = takes_pins(row, look, cx, move |this, key, cx| {
        this.shared.update(cx, |shared, cx| {
            shared.unpin_onto(key, (project_index, branch_index), tab_index, cx);
        });
    });
    let row = noted(row, move || format!("sidebar-tab-{project_index}-{branch_index}-{tab_index}"));
    let list = (Axis::Vertical, &shell.tab_hand);
    tab_row(row, (at, tab, link), list, p, cx, |row, faces, cx| {
        let icon_at = move || format!("tab-icon-{project_index}-{branch_index}-{tab_index}");
        let said = says.map_or_else(
            || chevron(look).into_any_element(),
            |sign| sign.in_column().into_any_element(),
        );
        let (Tab::Single(_), Some(face)) = (tab, faces.first()) else {
            let end = end_place().child(said);
            let stacked = faces.first().map(|face| badge::of(face, true, look));
            let stacked = stacked.map(|badge| badge.debug_selector(icon_at));
            return row.children(stacked).child(split_halves(faces, look, cx)).child(end);
        };
        let close = ("sidebar-tab-close", branch_index * 100 + tab_index);
        let mark = at_end(div().child(said), "sidebar-tab");
        let close = tab_close_button(close, at, ROW_GLYPH, p, cx)
            .debug_selector(move || format!("sidebar-tab-close-{tab_index}"));
        let close = shown_on_hover(row_sized(close), "sidebar-tab");
        let icon = badge::of(face, false, look).debug_selector(icon_at);
        let end = end_place().child(mark).child(close);
        let title = div()
            .id(("sidebar-tab-title", first))
            .debug_selector(move || format!("sidebar-tab-title-{first}"))
            .flex()
            .child(face.label("sidebar-tab", p));
        let title = title_with_end(title, end, true, "sidebar-tab");
        row.child(icon).child(title)
    })
}

/// The tab `tab` at `at` that another window holds, as its row in the sidebar of a window it was
/// torn off (`shell/torn.rs`): dimmed, and at its end, where it `restores` here, the button that
/// brings it back. Picked, the window shows that it's open in another window in its place, or,
/// a window torn off, brings that one in front; it isn't dragged.
fn away_row(
    (at, tab, link): ((usize, usize, usize), &Tab, Option<&Line>),
    (active, restores): (bool, bool),
    look: Look,
    cx: &Context<Shell>,
) -> (u64, AnyElement) {
    let (_, branch_index, tab_index) = at;
    let first = tab.first().id;
    let row = card_row(("sidebar-tab", branch_index * 100 + tab_index)).group("sidebar-tab");
    let row = Shell::tab_press(look.lit(row, active).pr(px(ROW_END)), at, cx);
    let row = row.debug_selector(move || format!("sidebar-tab-away-{first}"));
    let row = noted(row, move || format!("sidebar-tab-away-{first}"));
    let faces = Face::all(tab, link);
    let titles: Vec<&str> = faces.iter().map(|face| face.title.as_ref()).collect();
    let title = div()
        .id(("sidebar-tab-title", first))
        .flex()
        .child(cut_to_fit(titles.join("  ·  ")));
    let icon = faces.first().map(|face| badge::of(face, faces.len() > 1, look));
    let restore = restores.then(|| {
        let back = move |this: &mut Shell, window: &mut Window, cx: &mut Context<Shell>| {
            this.restore_tab(at, window, cx);
        };
        end_place().child(restore_button(("sidebar-tab-restore", first), cx, back))
    });
    let row = row.child(dimmed(icon, title)).children(restore);
    (first, row.into_any_element())
}

/// How much a row shows of a tab, a worktree or a project another window holds.
pub(super) const AWAY: f32 = 0.45;

/// What a row shows of a tab another window holds, its `icon` and its `title`, dimmed.
pub(super) fn dimmed(icon: Option<impl IntoElement>, title: impl IntoElement) -> Div {
    div()
        .flex_1()
        .min_w_0()
        .flex()
        .items_center()
        .gap(px(BADGE_GAP))
        .opacity(AWAY)
        .children(icon)
        .child(title)
}

/// The button at the end of the row of what another window holds that brings it back here,
/// `back`, known by `id`.
pub(super) fn restore_button<I, F>(
    id: I,
    cx: &Context<Shell>,
    back: F,
) -> impl IntoElement + use<I, F>
where
    I: Into<ElementId>,
    F: Fn(&mut Shell, &mut Window, &mut Context<Shell>) + 'static,
{
    let p = theme::palette(cx);
    row_sized(tab_button(id, p))
        .child(symbol("arrow.uturn.backward", ROW_GLYPH).weight(Weight::Medium))
        .tooltip(|window, cx| Tooltip::new("Restore to This Window").build(window, cx))
        .on_click(cx.listener(move |this, _, window, cx| {
            cx.stop_propagation();
            back(this, window, cx);
        }))
}

/// A split tab's panes, by their `faces`, side by side in its row after its badge, which has a
/// card stacked behind it, as Arc has them (`docs/sidebar.md` 5): each pane's title and, under
/// the pointer, its close button, with a hairline between the panes.
fn split_halves(faces: &[Face], look: Look, cx: &Context<Shell>) -> Div {
    let p = look.p;
    let mut parts: Vec<AnyElement> = Vec::new();
    for (at, face) in faces.iter().enumerate() {
        if at > 0 {
            let hairline = div().w(px(1.)).h(px(16.)).flex_shrink_0().bg(p.text.opacity(0.2));
            parts.push(hairline.into_any_element());
        }
        let close = pane_close_button("pane-chip-close", face.id, ROW_GLYPH, p, cx);
        let close = shown_on_hover(row_sized(close), "pane-half");
        let title = div()
            .id(("pane-half-title", face.id))
            .flex()
            .child(face.label("pane-half", p).flex_1());
        let half = div()
            .group("pane-half")
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .items_center()
            .child(title_with_end(title, close, false, "pane-half"));
        parts.push(half.into_any_element());
    }
    div()
        .flex_1()
        .min_w_0()
        .h_full()
        .flex()
        .items_center()
        .gap(px(10.))
        .children(parts)
}

/// What a row of the sidebar, known as `place`, says of its `activity` (`docs/activity.md`): its
/// work, and in a dot of the theme's accent that something in it waits for the person.
pub(super) fn sign(
    activity: Activity,
    place: impl FnOnce() -> String,
    look: Look,
    cx: &mut App,
) -> Option<Sign> {
    let waits = activity.attention.map(|_| look.p.waiting);
    Sign::new(place, activity.work, waits, cx)
}

/// The place at a row's end, as wide as a row's button, where what's in it is centred: so what
/// the rows say there, and their buttons, are in one column.
pub(super) fn end_place() -> Div {
    div()
        .relative()
        .size(px(ROW_BUTTON))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
}

/// `sign` at the end of a row of `group`, in the place of what shows there under the pointer, a
/// tab's × or a project's New worktree button, which it leaves to that while the pointer's on
/// the row. Only a chat or a terminal has something to say.
pub(super) fn at_end(sign: Div, group: &'static str) -> Div {
    div()
        .absolute()
        .inset_0()
        .flex()
        .items_center()
        .justify_center()
        .group_hover(group, gpui_kit::Styled::invisible)
        .child(sign)
}
