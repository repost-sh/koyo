//! The sidebar, on a card of its own (`docs/layout.md`): the projects of the space shown as rows,
//! each with its branches' rows under it (`branches.rs`), scrolling between the sidebar's top and
//! its foot, which stays: the Claude accounts' button, the spaces' marks and the + (`foot.rs`). A
//! space with no project shows the row that adds one. Two fingers across the sidebar swipe between
//! the spaces, the rows going with the space (`spaces::Swipe`). A project's row folds its branches
//! away under it and brings them back, and a project or a branch dragged by its row goes to another
//! place among its own (`shell/reorder.rs`), the order kept for the next launch. With **Tabs** in
//! the sidebar the tabs are here too, over and under the rows (`tab_rows.rs`), and the address bar
//! heads the sidebar while it's in it. The pinned pages' tiles, the address bar and the foot stay
//! as the rest scrolls, the unpinned pages' rows and the projects' together (`docs/layout.md`,
//! Sidebar). Right-clicked where nothing in it has a menu of its own, it opens the sidebar's
//! (`layout_menus::sidebar_menu`).

use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::base::ElementExt as _;
use gpui_kit::component::Sizable as _;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, Axis, Context, Div, InteractiveElement as _, IntoElement, ParentElement as _,
    StatefulInteractiveElement as _, Styled as _, Window, div, px,
};

use super::away::away_project;
use super::branches::{Checkout, branch_rows};
use super::edge_fade::edge_fade;
use super::rows::{AWAY, ROW_END, at_end, end_place, sidebar_row, sign};
use super::{Look, pill, shown_on_hover, tab_rows};
use crate::shell::noted;
use crate::model::{Front, Win};
use crate::place::Key;
use crate::projects::{NewWorktreeIn, project_menu};
use crate::settings;
use crate::shell::update_prompt;
use crate::shell::{
    Keep, List, Reorder, Row, RowInHand, Shell, add_project_row, cut_to_fit, icon_button, key_of,
    on_move, project_error, sidebar_menu, with_menu,
};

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
        .child(rows);
    let space = edge_fade(space, &shell.sidebar_scroll);
    let address = address.then(|| {
        let bar = div().flex_shrink_0().mb(px(tab_rows::GAP));
        bar.child(shell.sidebar_top.bar())
    });
    let (keeps, rows_keep) = (shell.tab_hand.clone(), shell.row_hand.clone());
    let area = div()
        .id("sidebar")
        .debug_selector(|| "sidebar".to_owned())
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
        .children(update_prompt::card(cx))
        .child(super::foot::bar(shell, window, cx))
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
    Reorder::rows(list, groups, shell.row_hand.clone(), px(tab_rows::GAP), on_drop)
}

/// A project's row, the `place`th listed and known by `key` as it moves, and, unless they're
/// folded away, its branches' rows, each dragged by its row to another place among them, the
/// order kept for the next launch: all of it on a pill of its own, as the pinned pages' tiles
/// are (`docs/sidebar.md` 10), which goes with it as it's dragged, dimmed where letting go of it
/// would tear it off into a window of its own (`shell/torn.rs`). Held by another window, it's a
/// dimmed row alone.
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
    pill(div(), shared.look)
        .when(torn, |group| group.opacity(AWAY))
        .flex()
        .flex_col()
        .gap_px()
        .child(project_row(shell, at, (&id, folded), shared.look, cx))
        .when_some(error, |group, error| {
            group.child(project_error(error, shared.look.p))
        })
        .when(!rows.is_empty(), |group| {
            let list = (List::Worktrees(project_index), Axis::Vertical, false);
            group.child(Reorder::rows(list, rows, shell.row_hand.clone(), px(1.), on_drop))
        })
}

/// A project's row: its name, and under the pointer its New worktree button, on this machine,
/// where its git is, its branches under it unless they're `folded` away. Clicked, it folds them
/// away or brings them back, kept for the next launch. Folded, it says at its end what goes on in
/// the project, as a branch's row does (`docs/activity.md`); the New worktree button takes that
/// place under the pointer. It's the `place`th listed, known by `key` as it moves, its own `id`.
fn project_row(
    shell: &Shell,
    (place, key, project_index): (usize, u64, usize),
    (id, folded): (&Rc<Key>, bool),
    look: Look,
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
        at_end(mark.in_column().debug_selector(name), "sidebar-project")
    });
    let new_worktree = Some(Key::clone(id)).map(|new| {
        icon_button(
            ("sidebar-new-worktree", project_index),
            IconName::GitBranchPlus,
            "New worktree",
            cx,
        )
        .small()
        .debug_selector(move || format!("sidebar-new-worktree-{project_index}"))
        .on_click(move |_, window, cx| {
            cx.stop_propagation();
            window.dispatch_action(Box::new(NewWorktreeIn(new.clone())), cx);
        })
    });
    let (toggled, menu) = (Rc::clone(id), Rc::clone(id));
    let row = (look.lit(sidebar_row(("sidebar-project", project_index)), false))
        .debug_selector(move || format!("sidebar-project-{project_index}"))
        .group("sidebar-project")
        .on_click(move |_, _, cx| {
            settings::update(cx, |settings| settings.toggle_folded(&toggled));
        })
        .text_color(look.p.muted)
        .child(
            cut_to_fit(name)
                .debug_selector(move || format!("sidebar-project-name-{project_index}"))
                .flex_1(),
        )
        .pr(px(ROW_END))
        .child(
            end_place()
                .child(shown_on_hover(div(), "sidebar-project").children(new_worktree))
                .children(mark),
        );
    let held = RowInHand {
        row: Row::Project(Rc::clone(id)),
        name: name_of(shell, project_index, cx),
    };
    let at = (List::Projects, key, place);
    let row = shell.row_hand.lift_as(row, at, held, Axis::Vertical);
    let here = (shell.shared.read(cx).workspace.projects[project_index].here())
        .map(|seat| seat.path.clone());
    let row = with_menu(row, move |_, cx| project_menu(&menu, here.as_deref(), cx));
    noted(row, move || format!("sidebar-project-{project_index}"))
}

/// What the project at `project_index` is called in the sidebar.
fn name_of(shell: &Shell, project_index: usize, cx: &App) -> gpui_kit::SharedString {
    shell.shared.read(cx).workspace.projects[project_index]
        .name
        .clone()
}
