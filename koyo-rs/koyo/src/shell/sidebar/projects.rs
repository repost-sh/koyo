//! The sidebar, on the window's glass (`docs/layout.md`): the projects of the space shown, each its
//! name over its branches' headers (`branches.rs`), scrolling from the sidebar's top to its foot,
//! which floats over the rows' end and stays: Liquid Glass for Settings, the spaces' marks, the
//! Claude accounts' button and the + (`foot.rs`), with the update's card over it while there's
//! one. The rows scroll on under it, seen through its glass, and end clear of it. A space with no
//! project shows the row that adds one. Two fingers across the sidebar swipe between the spaces,
//! the rows going with the space (`spaces::Swipe`). A project's row folds its branches away
//! under it and brings them back, and a project or a branch dragged by its row goes to another
//! place among its own (`shell/reorder.rs`), the order kept for the next launch. With **Tabs** in
//! the sidebar the tabs are here too, over and under the rows (`tab_rows.rs`), and the address bar
//! heads the sidebar while it's in it. The pinned pages' tiles, the address bar and the foot stay
//! as the rest scrolls, the unpinned pages' rows and the projects' together (`docs/layout.md`,
//! Sidebar). Right-clicked where nothing in it has a menu of its own, it opens the sidebar's
//! (`layout_menus::sidebar_menu`).

use std::rc::Rc;

use gpui_kit::base::ElementExt as _;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, Axis, Bounds, Context, Div, ElementId, Entity, FontWeight,
    InteractiveElement as _, IntoElement, MouseButton, MouseDownEvent, ParentElement as _, Pixels,
    SharedString, Stateful, StatefulInteractiveElement as _, Styled as _, Window, div, px,
};

use super::away::away_project;
use super::branches::{Checkout, branch_rows};
use super::edge_fade::edge_fade;
use super::rows::{AWAY, sign};
use super::{INSET, Look, ROUNDED, fold_chevron, tab_rows};
use crate::shell::noted;
use crate::model::{Front, Win};
use crate::place::Key;
use crate::projects::project_menu;
use crate::settings;
use crate::shell::update_prompt;
use crate::symbol::{Weight, symbol};
use crate::shell::{
    Keep, List, Reorder, Row, RowInHand, Shell, add_project_row, cut_to_fit, key_of,
    on_move, project_error, row_shape, sidebar_menu, with_menu,
};

/// A project's row, its name's size, how far in from its end its menu is, and the gap between
/// its name and its chevron, and on to what it says while it's folded.
const TITLE_ROW: f32 = 36.;
const NAME: f32 = 15.;
const TITLE_END: f32 = 3.5;
const FOLD_GAP: f32 = 6.;
/// The glyph of a project's menu.
const MENU: f32 = 15.;
/// Between a project's name and its worktrees, between its worktrees, and between projects.
const UNDER_NAME: f32 = 1.5;
const BETWEEN_WORKTREES: f32 = 5.;
const BETWEEN_PROJECTS: f32 = 27.;
/// Where the foot floats: in from the sidebar's sides and up from its bottom, which with the
/// sidebar's own room round what's in it (`frame.rs`) is as far in as the phone's bar is; and the
/// room the rows leave between their end and it, scrolled to the bottom.
const FOOT_SIDE: f32 = 4.;
const FOOT_BOTTOM: f32 = 6.;
const FOOT_CLEAR: f32 = 8.;

/// What every project's rows are drawn by, read once for them all as the sidebar is: its shades,
/// whether the tabs are in it, each branch's under the branch's row, the checkout's tab in
/// front among them, if one is, the pill, and how wide "checkout" is drawn.
#[derive(Clone, Copy)]
pub(super) struct Shared {
    pub(super) look: Look,
    pub(super) tabs: bool,
    pub(super) shown: Option<(usize, usize, usize)>,
    pub(super) checkout: Checkout,
}

pub fn sidebar(shell: &Shell, window: &mut Window, cx: &mut Context<Shell>) -> impl IntoElement {
    let settings = settings::get(cx);
    let (tabs, address) = (settings.tabs_in_sidebar(), settings.address_in_sidebar());
    let front = shell.shared.read(cx).workspace.front(shell.win);
    let (shown, loose) = (
        front.and_then(Front::checkout),
        front.and_then(Front::loose),
    );
    let look = Look::of(cx);
    let shared = Shared {
        look,
        tabs,
        shown,
        checkout: Checkout::measured(window, cx),
    };
    let main = shell.win == Win::Main;
    let projects = shell.shared.read(cx).space_projects(shell.win, cx);
    let rows = if projects.is_empty() {
        main.then(|| {
            let row = add_project_row("sidebar-add-project", look.p);
            noted(row.debug_selector(|| "sidebar-add-project".to_owned()), || {
                "sidebar-add-project".to_owned()
            })
            .into_any_element()
        })
    } else {
        Some(project_list(shell, projects, shared, window, cx).into_any_element())
    };
    let rows = (shell.carry(div(), cx))
        .flex_shrink_0()
        .flex()
        .flex_col()
        .children(rows);
    let pages = main || !shell.shared.read(cx).workspace.loose(shell.win).is_empty();
    let unpinned = (tabs && pages).then(|| tab_rows::unpinned(shell, loose, look, cx));
    let foot_room = window.use_keyed_state("sidebar-foot-room", cx, |_, _| Pixels::ZERO);
    let under_foot = *foot_room.read(cx) + px(FOOT_BOTTOM + FOOT_CLEAR);
    let space = div()
        .id("sidebar-space")
        .debug_selector(|| "sidebar-space".to_owned())
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .track_scroll(&shell.sidebar_scroll)
        .flex()
        .flex_col()
        .children(unpinned)
        .child(rows)
        .child(div().flex_shrink_0().h(under_foot));
    let space = edge_fade(space, &shell.sidebar_scroll);
    let address = address.then(|| {
        let bar = div().flex_shrink_0().mb(px(tab_rows::GAP));
        bar.child(shell.sidebar_top.bar())
    });
    let (keeps, rows_keep) = (shell.tab_hand.clone(), shell.row_hand.clone());
    let foot = div()
        .absolute()
        .left(px(FOOT_SIDE))
        .right(px(FOOT_SIDE))
        .bottom(px(FOOT_BOTTOM))
        .on_children_prepainted(measures_foot(foot_room))
        .child(
            (div().flex().flex_col())
                .children(update_prompt::card(cx))
                .child(super::foot::bar(shell, window, cx)),
        );
    let area = div()
        .id("sidebar")
        .debug_selector(|| "sidebar".to_owned())
        .relative()
        .flex_1()
        .min_h_0()
        .flex()
        .flex_col()
        .on_scroll(cx.listener(Shell::swipe))
        .on_prepaint(move |bounds, _, _| {
            keeps.keeps_at(Keep::Sidebar, bounds);
            rows_keep.keeps_at(Keep::Sidebar, bounds);
        });
    with_menu(area, |_, cx| sidebar_menu(cx))
        .children(address)
        .children(
            (tabs && main)
                .then(|| tab_rows::pinned(shell, look, cx))
                .flatten(),
        )
        .child(space)
        .child(foot)
}

/// What hears how high the foot that floats over the rows is, the update's card over it
/// included, once it's laid out, for the rows to end clear of it, in `room`: told a frame late,
/// as the rows were laid out first.
fn measures_foot(room: Entity<Pixels>) -> impl Fn(Vec<Bounds<Pixels>>, &mut Window, &mut App) {
    move |children, _, cx| {
        let high = children.first().map_or(Pixels::ZERO, |foot| foot.size.height);
        if high != *room.read(cx) {
            let room = room.clone();
            cx.defer(move |cx| {
                room.update(cx, |room, cx| {
                    *room = high;
                    cx.notify();
                });
            });
        }
    }
}

/// The space's `projects`, by their place in the workspace, each a row and its branches', dragged
/// by its row to another place among them: the order's saved.
fn project_list(
    shell: &Shell,
    projects: Vec<usize>,
    shared: Shared,
    window: &mut Window,
    cx: &mut Context<Shell>,
) -> Reorder {
    let groups = (projects.iter().enumerate())
        .map(|(place, &project_index)| {
            let key = key_of(&shell.shared.read(cx).workspace.projects[project_index].key);
            let at = (place, key, project_index);
            (
                key,
                project_group(shell, at, shared, window, cx).into_any_element(),
            )
        })
        .collect();
    let on_drop = on_move(cx, move |this, from, to, cx| {
        this.shared.update(cx, |shared, cx| {
            shared.move_project_among(&projects, from, to, cx);
        });
    });
    let list = (List::Projects, Axis::Vertical, false);
    Reorder::rows(list, groups, shell.row_hand.clone(), px(BETWEEN_PROJECTS), on_drop)
}

/// A project's row, the `place`th listed and known by `key` as it moves, and, unless they're
/// folded away, its branches' rows, each dragged by its row to another place among them, the
/// order kept for the next launch: each a header over its tabs' rows on a card, as the phone has
/// them (`rows.rs`). They go with it as it's dragged, dimmed where letting go of it would tear it
/// off into a window of its own (`shell/torn.rs`). Held by another window, it's a dimmed row
/// alone.
fn project_group(
    shell: &Shell,
    (place, key, project_index): (usize, u64, usize),
    shared: Shared,
    window: &mut Window,
    cx: &mut Context<Shell>,
) -> Div {
    let model = shell.shared.read(cx);
    let project = &model.workspace.projects[project_index];
    let holder = model.workspace.project_holder(project_index);
    if holder.elsewhere_from(shell.win) {
        let selected = model.workspace.active_project(shell.win) == Some(project_index);
        let restores = model.workspace.comes_back_to(shell.win, holder);
        let name = project.name.clone();
        return away_project((project_index, name), (selected, restores), shared.look, cx);
    }
    let folded = settings::get(cx).is_folded(&project.key);
    let id = Rc::new(project.key.clone());
    let selected = (model.workspace.active_project(shell.win) == Some(project_index))
        .then_some(project.active_branch(shell.win));
    let listed = if folded {
        Vec::new()
    } else {
        model.workspace.branches_listed(shell.win, project_index)
    };
    let error = project.error().cloned();
    let rows: Vec<(u64, AnyElement)> = (listed.into_iter())
        .map(|branch_index| {
            let model = shell.shared.read(cx);
            let unit = &model.workspace.projects[project_index].branches[branch_index];
            let key = key_of(&unit.id);
            let prefix = model.own_prefix((project_index, &unit.host), cx).map(str::to_owned);
            let at = (project_index, branch_index, key);
            let selected = selected == Some(branch_index);
            (
                key,
                branch_rows(shell, at, selected, prefix.as_deref(), shared, window, cx),
            )
        })
        .collect();
    let on_drop = on_move(cx, move |this, from, to, cx| {
        this.shared.update(cx, |shared, cx| {
            shared.move_worktree(project_index, from, to, cx);
        });
    });
    let at = (place, key, project_index);
    let torn = shell.row_hand.torn() == Some(key);
    let hand = shell.row_hand.clone();
    div()
        .when(torn, |group| group.opacity(AWAY))
        .flex()
        .flex_col()
        .gap(px(UNDER_NAME))
        .child(project_row(shell, at, (&id, folded), shared.look, window, cx))
        .when_some(error, |group, error| {
            group.child(project_error(error, shared.look.p))
        })
        .when(!rows.is_empty(), |group| {
            let list = (List::Worktrees(project_index), Axis::Vertical, false);
            group.child(Reorder::rows(list, rows, hand, px(BETWEEN_WORKTREES), on_drop))
        })
}

/// A project's row, as the apps head a project: its name, the chevron that folds its branches
/// away under it and brings them back, and its menu at its end, the project's menu, as a
/// right-click on the row opens it (`project_menu`), New Worktree in it. Clicked, it folds or
/// unfolds, kept for the next launch. Folded, it says after its chevron what goes on in the
/// project, as a branch's header does (`docs/activity.md`). It's the `place`th listed, known by
/// `key` as it moves, its own `id`.
fn project_row(
    shell: &Shell,
    (place, key, project_index): (usize, u64, usize),
    (id, folded): (&Rc<Key>, bool),
    look: Look,
    window: &mut Window,
    cx: &mut Context<Shell>,
) -> impl IntoElement + use<> {
    let mark = folded.then(|| {
        let place = || format!("sidebar-project-{key}");
        let model = shell.shared.read(cx);
        let activity = model.project_activity(&model.workspace.projects[project_index], cx);
        sign(activity, place, look, cx)
    });
    let name = (shell.shared.read(cx).workspace.projects[project_index].name).clone();
    let mark = (mark.flatten()).map(|mark| {
        let name = move || format!("sidebar-project-mark-{project_index}");
        mark.in_line().debug_selector(name)
    });
    let chevron = fold_chevron(("sidebar-project-fold", key), folded, window, cx);
    let heading = (div().flex_1().min_w_0().flex().items_center().gap(px(FOLD_GAP)))
        .child(
            named(name).debug_selector(move || format!("sidebar-project-name-{project_index}")),
        )
        .child(div().flex_shrink_0().text_color(look.muted).child(chevron))
        .children(mark);
    let here = (shell.shared.read(cx).workspace.projects[project_index].here())
        .map(|seat| seat.path.clone());
    let (toggled, menu, more, there) = (Rc::clone(id), Rc::clone(id), Rc::clone(id), here.clone());
    let more = div()
        .id(("sidebar-project-menu", project_index))
        .debug_selector(move || format!("sidebar-project-menu-{project_index}"))
        .size(px(TITLE_ROW))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .text_color(look.muted)
        .cursor_pointer()
        .child(symbol("ellipsis", MENU).weight(Weight::Medium))
        .on_mouse_down(MouseButton::Left, move |event: &MouseDownEvent, window, cx| {
            cx.stop_propagation();
            project_menu(&more, there.as_deref(), cx).show(event.position, window, cx);
        })
        .on_click(|_, _, cx| cx.stop_propagation());
    let row = (look.lit(title_row(("sidebar-project", project_index)), false))
        .debug_selector(move || format!("sidebar-project-{project_index}"))
        .group("sidebar-project")
        .on_click(move |_, _, cx| {
            settings::update(cx, |settings| settings.toggle_folded(&toggled));
        })
        .text_color(look.p.text)
        .child(heading)
        .child(more);
    let held = RowInHand {
        row: Row::Project(Rc::clone(id)),
        name: name_of(shell, project_index, cx),
    };
    let at = (List::Projects, key, place);
    let row = shell.row_hand.lift_as(row, at, held, Axis::Vertical);
    let row = with_menu(row, move |_, cx| project_menu(&menu, here.as_deref(), cx));
    noted(row, move || format!("sidebar-project-{project_index}"))
}

/// A project's row's shape, its name heading its worktrees as the apps head a project: the row
/// of one another window holds too (`away.rs`).
pub(super) fn title_row(id: impl Into<ElementId>) -> Stateful<Div> {
    row_shape(id)
        .h(px(TITLE_ROW))
        .pl(px(INSET))
        .pr(px(TITLE_END))
        .gap_0()
        .rounded(px(ROUNDED))
}

/// A project's `name` on its row, as large and as heavy as the apps set it, cut short to fit.
pub(super) fn named(name: SharedString) -> Div {
    cut_to_fit(name).text_size(px(NAME)).font_weight(FontWeight::SEMIBOLD)
}

/// What the project at `project_index` is called in the sidebar.
fn name_of(shell: &Shell, project_index: usize, cx: &App) -> SharedString {
    shell.shared.read(cx).workspace.projects[project_index]
        .name
        .clone()
}
