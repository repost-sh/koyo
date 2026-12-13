//! A branch's tabs as rows under its row while the tabs are in the sidebar (`docs/layout.md`,
//! Sidebar), and the rows the unpinned pages and the pinned pages' tiles share with them: the one
//! shown a pill. A tab says at its end what goes on in it (`docs/activity.md`).

use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::base::motion::{Transition, transition};
use gpui_kit::component::Sizable as _;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, Axis, Context, Div, ElementId, InteractiveElement as _, IntoElement,
    ParentElement as _, Stateful, Styled as _, Window, div, px,
};
use koyo_agent::activity::Activity;

use super::pinned::takes_pins;
use super::{Look, shown_on_hover};
use crate::shell::noted;
use crate::chat::Sign;
use crate::checklist::Line;
use crate::model::{Spot, Tab};
use crate::pane::{ROW_BUTTON, ROW_GLYPH, row_sized};
use crate::hosts::Hosts;
use crate::shell::elements::pane_close_button;
use crate::shell::{
    Face, MOTION, Shell, cut_to_fit, icon_button, row_shape, tab_area, tab_close_button, tab_list,
    tab_row, title_with_end,
};

/// A tab's row, and an unpinned page's.
const ROW: f32 = 36.;
/// Between a branch's tabs' rows, and between the unpinned pages'.
pub(super) const GAP: f32 = 2.;
/// The tabs' icons.
pub(super) const TAB_ICON: f32 = 16.;
/// How far in from a row's end what's there sits, in a place as wide as a row's button: a tab's ×
/// or what it says, a branch's, a project's New worktree button (`end_place`).
pub(super) const ROW_END: f32 = 6.;

/// A row in the sidebar: a tab's, an unpinned page's. A row's shape (`row_shape`), taller and
/// rounder, its icon first, on its badge (`Look::badge`), its text after.
pub(super) fn sidebar_row(id: impl Into<ElementId>) -> Stateful<Div> {
    row_shape(id)
        .h(px(ROW))
        .gap(px(10.))
        .rounded(px(super::ROUNDED))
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
    let rows: Vec<_> = (listed.iter().zip(says))
        .map(|(&tab_index, says)| {
            let (at, tab) = (
                (project_index, branch_index, tab_index),
                &unit.tabs()[tab_index],
            );
            let active = shown == Some(at);
            let torn = shell.tab_hand.torn() == Some(tab.first().id);
            let holder = unit.held(tab_index).unwrap_or_default();
            if holder == shell.win && !torn {
                tab_row_of(shell, (at, tab, link.as_ref()), (says, active), look, cx)
            } else {
                let restores = workspace.comes_back_to(shell.win, holder);
                away_row((at, tab, link.as_ref()), (active, restores), look, cx)
            }
        })
        .collect();
    let list = ((project_index, branch_index), Axis::Vertical);
    let height = listed.len() as f32 * (ROW + GAP);
    let tabs = tab_list(&shell.tab_hand, list, (rows, listed), px(GAP), look.p, cx);
    let sliding = div()
        .flex_shrink_0()
        .overflow_hidden()
        .when(open < 1., |sliding| sliding.h(px(height * open)))
        .child(div().pt(px(GAP)).child(tabs));
    Some(tab_area(sliding))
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
    let row = sidebar_row(("sidebar-tab", branch_index * 100 + tab_index)).group("sidebar-tab");
    let row = Shell::tab_press(look.lit(row, active).pr(px(ROW_END)), at, cx);
    let row = takes_pins(row, look, cx, move |this, key, cx| {
        this.shared.update(cx, |shared, cx| {
            shared.unpin_onto(key, (project_index, branch_index), tab_index, cx);
        });
    });
    let row = noted(row, move || format!("sidebar-tab-{project_index}-{branch_index}-{tab_index}"));
    let list = (Axis::Vertical, &shell.tab_hand);
    tab_row(row, (at, tab, link), list, p, cx, |row, faces, cx| {
        let (Tab::Single(_), Some(face)) = (tab, faces.first()) else {
            let end = says.map(|sign| end_place().child(sign.in_column()));
            return row.child(split_halves(faces, look, cx)).children(end);
        };
        let close = ("sidebar-tab-close", branch_index * 100 + tab_index);
        let mark = says.map(|sign| at_end(sign.in_column(), "sidebar-tab"));
        let hidden = !active || mark.is_some();
        let shown = !hidden || mark.is_some();
        let close = tab_close_button(close, at, ROW_GLYPH, p, cx)
            .debug_selector(move || format!("sidebar-tab-close-{tab_index}"));
        let close = row_sized(close).when(hidden, |close| shown_on_hover(close, "sidebar-tab"));
        let icon = look.badge(face.icon(TAB_ICON)).debug_selector(move || {
            format!("tab-icon-{project_index}-{branch_index}-{tab_index}")
        });
        let end = end_place().children(mark).child(close);
        let title = div()
            .id(("sidebar-tab-title", first))
            .debug_selector(move || format!("sidebar-tab-title-{first}"))
            .flex()
            .child(face.label("sidebar-tab", p));
        let title = title_with_end(title, end, shown, "sidebar-tab");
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
    let row = sidebar_row(("sidebar-tab", branch_index * 100 + tab_index)).group("sidebar-tab");
    let row = Shell::tab_press(look.lit(row, active).pr(px(ROW_END)), at, cx);
    let row = row.debug_selector(move || format!("sidebar-tab-away-{first}"));
    let row = noted(row, move || format!("sidebar-tab-away-{first}"));
    let faces = Face::all(tab, link);
    let titles: Vec<&str> = faces.iter().map(|face| face.title.as_ref()).collect();
    let title = div()
        .id(("sidebar-tab-title", first))
        .flex()
        .child(cut_to_fit(titles.join("  ·  ")));
    let icon = faces.first().map(|face| look.badge(face.icon(TAB_ICON)));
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
        .gap(px(10.))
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
    icon_button(id, IconName::Undo2, "Restore to This Window", cx)
        .small()
        .on_click(cx.listener(move |this, _, window, cx| {
            cx.stop_propagation();
            back(this, window, cx);
        }))
}

/// A split tab's panes, by their `faces`, side by side in its row, as Arc has them
/// (`docs/sidebar.md` 5): each pane's icon on its badge, as a single tab's row has it, then its
/// title and, under the pointer, its close button, with a hairline between the panes.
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
            .gap(px(10.))
            .child(look.badge(face.icon(TAB_ICON)))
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
/// work, and in an indigo dot that something in it waits for the person.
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
