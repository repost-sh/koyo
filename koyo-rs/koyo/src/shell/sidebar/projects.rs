//! The sidebar, on a card of its own (`docs/layout.md`): the projects of the space shown as rows,
//! each with its branches' rows under it, scrolling between the sidebar's top and its foot, which
//! stays: the Claude accounts' button, the spaces' marks and the + (`foot.rs`). A space with no
//! project shows the row that adds one. Two fingers across the sidebar swipe between the spaces,
//! the rows going with the space (`spaces::Swipe`). A project's row folds its branches away under
//! it and brings them back, and a project or a branch dragged by its row goes to another place
//! among its own (`shell/reorder.rs`), the order kept for the next launch. With **Tabs** in the
//! sidebar the tabs are here too, over and under the rows (`tab_rows.rs`), and the address bar
//! heads the sidebar while it's in it. The pinned pages' tiles, the address bar and the foot stay
//! as the rest scrolls, the unpinned pages' rows and the projects' together (`docs/layout.md`,
//! Sidebar). Right-clicked where nothing in it has a menu of its own, it opens the sidebar's
//! (`layout_menus::sidebar_menu`).

use std::path::Path;
use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::base::ElementExt as _;
use gpui_kit::component::Sizable as _;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, Axis, Context, Div, InteractiveElement as _, IntoElement, ParentElement as _,
    Stateful, StatefulInteractiveElement as _, Styled as _, Window, div, px,
};

use super::edge_fade::edge_fade;
use super::rows::{
    AWAY, ROW_END, at_end, branch_tabs, end_place, restore_button, sidebar_row, sign,
};
use super::{Look, ROUNDED, noted, pill, shown_on_hover, tab_rows};
use crate::model::{BranchUnit, Front, Win};
use crate::projects::{NewWorktreeIn, project_menu, worktree_menu};
use crate::settings;
use crate::shell::update_prompt;
use crate::shell::{
    Keep, List, Reorder, Row, RowInHand, Shell, add_project_row, ellipsized, icon, icon_button,
    key_of, on_move, project_error, row_shape, sidebar_menu, with_menu,
};

/// What every project's rows are drawn by, read once for them all as the sidebar is: its shades,
/// whether the tabs are in it, each branch's under the branch's row, and the checkout's tab in
/// front among them, if one is, the pill.
#[derive(Clone, Copy)]
struct Shared {
    look: Look,
    tabs: bool,
    shown: Option<(usize, usize, usize)>,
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
    let shared = Shared { look, tabs, shown };
    let projects = shell.shared.read(cx).space_projects(shell.win, cx);
    let rows = if projects.is_empty() {
        add_project_row("sidebar-add-project", look.p).into_any_element()
    } else {
        project_list(shell, projects, shared, window, cx).into_any_element()
    };
    let rows = (shell.carry(div(), cx))
        .flex_shrink_0()
        .flex()
        .flex_col()
        .child(rows);
    let main = shell.win == Win::Main;
    let unpinned = (tabs && main).then(|| tab_rows::unpinned(shell, loose, look, cx));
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
            let key = key_of(&shell.shared.read(cx).workspace.projects[project_index].path);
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
    if (model.workspace.project_holder(project_index)).elsewhere_from(shell.win) {
        let selected = model.workspace.active_project(shell.win) == Some(project_index);
        let name = project.name.clone();
        return away_project((project_index, name), selected, shared.look, cx);
    }
    let folded = settings::get(cx).is_folded(&project.path);
    let path = Rc::<Path>::from(project.path.as_path());
    let selected = (model.workspace.active_project(shell.win) == Some(project_index))
        .then_some(project.active_branch(shell.win));
    let prefix = model.own_prefix(project_index, cx).map(str::to_owned);
    let listed = if folded {
        Vec::new()
    } else {
        model.workspace.branches_listed(shell.win, project_index)
    };
    let error = project.error.clone();
    let rows: Vec<(u64, AnyElement)> = (listed.into_iter())
        .map(|branch_index| {
            let unit = &shell.shared.read(cx).workspace.projects[project_index].branches;
            let key = key_of(&unit[branch_index].worktree.path);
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
        .child(project_row(shell, at, (&path, folded), shared.look, cx))
        .when_some(error, |group, error| {
            group.child(project_error(error, shared.look.p))
        })
        .when(!rows.is_empty(), |group| {
            let list = (List::Worktrees(project_index), Axis::Vertical, false);
            group.child(Reorder::rows(list, rows, shell.row_hand.clone(), px(1.), on_drop))
        })
}

/// A project's row: its name, and under the pointer its New worktree button, its branches under
/// it unless they're `folded` away. Clicked, it folds them
/// away or brings them back, kept for the next launch. Folded, it says at its end what goes on in
/// the project, as a branch's row does (`docs/activity.md`); the New worktree button takes that
/// place under the pointer. It's the `place`th listed, known by `key`, its folder `path`.
fn project_row(
    shell: &Shell,
    (place, key, project_index): (usize, u64, usize),
    (path, folded): (&Rc<Path>, bool),
    look: Look,
    cx: &mut Context<Shell>,
) -> impl IntoElement + use<> {
    let mark = folded.then(|| {
        let place = || format!("sidebar-project-{}", path.display());
        let model = shell.shared.read(cx);
        let activity = model.project_activity(&model.workspace.projects[project_index], cx);
        sign(activity, place, look, cx)
    });
    let name = (shell.shared.read(cx).workspace.projects[project_index].name).clone();
    let mark = (mark.flatten()).map(|mark| {
        let name = move || format!("sidebar-project-mark-{project_index}");
        at_end(mark.in_column().debug_selector(name), "sidebar-project")
    });
    let new = Rc::clone(path);
    let new_worktree = icon_button(
        ("sidebar-new-worktree", project_index),
        IconName::GitBranchPlus,
        "New worktree",
        cx,
    )
    .small()
    .debug_selector(move || format!("sidebar-new-worktree-{project_index}"))
    .on_click(move |_, window, cx| {
        cx.stop_propagation();
        window.dispatch_action(Box::new(NewWorktreeIn(new.to_path_buf())), cx);
    });
    let (toggled, menu) = (Rc::clone(path), Rc::clone(path));
    let row = (look.lit(sidebar_row(("sidebar-project", project_index)), false))
        .debug_selector(move || format!("sidebar-project-{project_index}"))
        .group("sidebar-project")
        .on_click(move |_, _, cx| {
            settings::update(cx, |settings| settings.toggle_folded(&toggled));
        })
        .text_color(look.p.muted)
        .child(
            ellipsized(name)
                .debug_selector(move || format!("sidebar-project-name-{project_index}"))
                .flex_1(),
        )
        .pr(px(ROW_END))
        .child(
            end_place()
                .child(shown_on_hover(div(), "sidebar-project").child(new_worktree))
                .children(mark),
        );
    let held = RowInHand {
        row: Row::Project(Rc::clone(path)),
        name: name_of(shell, project_index, cx),
    };
    let at = (List::Projects, key, place);
    let row = shell.row_hand.lift_as(row, at, held, Axis::Vertical);
    let row = with_menu(row, move |_, cx| project_menu(&menu, cx));
    noted(row, move || format!("sidebar-project-{project_index}"))
}

/// A branch's row and, while the tabs are in the sidebar, its tabs' rows under it
/// (`rows::branch_tabs`), which go with it as it's dragged, dimmed where letting go of it would
/// tear it off into a window of its own (`shell/torn.rs`). Held by another window, it's a dimmed
/// row alone.
fn branch_rows(
    shell: &Shell,
    at: (usize, usize, u64),
    selected: bool,
    prefix: Option<&str>,
    shared: Shared,
    window: &mut Window,
    cx: &mut Context<Shell>,
) -> AnyElement {
    let workspace = &shell.shared.read(cx).workspace;
    if (workspace.unit_holder(at.0, at.1)).elsewhere_from(shell.win) {
        let title = workspace.projects[at.0].branches[at.1].title(prefix);
        return away_branch((at.0, at.1), title, selected, shared.look, cx).into_any_element();
    }
    let tabs = (shared.tabs).then(|| {
        let drawn = (shared.shown, shared.look);
        branch_tabs(shell, at, drawn, window, cx)
    });
    let tabs = tabs.flatten();
    let row = branch_row(shell, at, (selected, tabs.is_some()), prefix, shared, cx);
    let torn = shell.row_hand.torn() == Some(at.2);
    (div().flex().flex_col().child(row).children(tabs))
        .when(torn, |rows| rows.opacity(AWAY))
        .into_any_element()
}

/// A branch's row, one step in from its project's, the `branch_index`th of its project's and known
/// by `key` as it moves, `selected` or not, lit as selected unless its tabs are `listed` under it,
/// where the one shown is, and saying what goes on in it but for what they say, its title leaving off the prefix the person's own
/// branches carry in its project. Clicked with the tabs on the top rail it's selected; with them
/// in the sidebar its tabs collapse or come back (`BranchUnit::toggle_collapsed`), kept with the
/// window for the next launch, and nothing's selected: a tab picked selects its branch
/// (`docs/layout.md`, Sidebar). A branch with no tab has none to collapse, and is selected
/// wherever the tabs are.
/// Dragged, it goes to another place among them.
fn branch_row(
    shell: &Shell,
    (project_index, branch_index, key): (usize, usize, u64),
    (selected, listed): (bool, bool),
    prefix: Option<&str>,
    shared: Shared,
    cx: &mut Context<Shell>,
) -> impl IntoElement + use<> {
    let (look, tabs) = (shared.look, shared.tabs);
    let p = look.p;
    let model = shell.shared.read(cx);
    let branch = &model.workspace.projects[project_index].branches[branch_index];
    let (title, is_main) = (branch.title(prefix), branch.is_main());
    let root = Rc::<Path>::from(branch.worktree.path.as_path());
    let held = RowInHand {
        row: Row::Worktree(Rc::clone(&root)),
        name: title.clone(),
    };
    let (activity, waiting) = model.checkout_status(&root, listed, cx);
    let place = || format!("sidebar-branch-{}", root.display());
    let mark = sign(activity, place, look, cx).map(|mark| {
        let name = move || format!("sidebar-branch-mark-{project_index}-{branch_index}");
        mark.in_column().debug_selector(name)
    });
    let menu = root;
    let weak = cx.weak_entity();
    let id = ("sidebar-branch", project_index * 100 + branch_index);
    let shape = row_shape(id).rounded(px(ROUNDED)).pr(px(ROW_END));
    let row = with_menu(look.lit(shape, selected && !listed), move |_, cx| {
        let terminals = weak.read_with(cx, |shell, cx| shell.shared.read(cx).has_terminals(&menu));
        worktree_menu(&menu, is_main, terminals.unwrap_or(false))
    })
    .debug_selector(move || format!("sidebar-branch-{project_index}-{branch_index}"))
    .when(!selected, |row| row.text_color(p.muted))
    .on_click(cx.listener(move |this, _, _, cx| {
        let by = this.win;
        this.shared.update(cx, |shared, cx| {
            let unit = shared.workspace.unit_mut(project_index, branch_index);
            let folded = tabs && unit.is_some_and(BranchUnit::toggle_collapsed);
            if !folded {
                (shared.workspace).select_branch(by, project_index, branch_index);
            }
            cx.notify();
        });
        cx.notify();
    }));
    let list = (List::Worktrees(project_index), key, branch_index);
    let row = shell.row_hand.lift_as(row, list, held, Axis::Vertical);
    row.child(
        div()
            .debug_selector(move || format!("sidebar-branch-icon-{project_index}-{branch_index}"))
            .flex_shrink_0()
            .child(icon(IconName::GitBranch, 13.)),
    )
    .child(ellipsized(title))
    .when(is_main, |row| {
        row.child(div().text_xs().text_color(p.muted).child("checkout"))
    })
    .when(waiting > 0, |row| {
        row.child(crate::terminals::waiting_badge(waiting, p))
    })
    .child(div().flex_1())
    .children(mark.map(|mark| end_place().child(mark)))
}

/// What the project at `project_index` is called in the sidebar.
fn name_of(shell: &Shell, project_index: usize, cx: &App) -> gpui_kit::SharedString {
    shell.shared.read(cx).workspace.projects[project_index]
        .name
        .clone()
}

/// The project at `project_index`, named `name`, that another window holds, as its row in the
/// main window's sidebar ([`away_row`]), its worktrees not listed.
fn away_project(
    (project_index, name): (usize, gpui_kit::SharedString),
    selected: bool,
    look: Look,
    cx: &Context<Shell>,
) -> Div {
    let shape = sidebar_row(("sidebar-project", project_index))
        .debug_selector(move || format!("sidebar-project-away-{project_index}"));
    let pick = move |this: &mut Shell, cx: &mut Context<Shell>| {
        this.shared.update(cx, |shared, cx| {
            shared.workspace.show_project(project_index);
            cx.notify();
        });
    };
    let back = move |this: &mut Shell, window: &mut Window, cx: &mut Context<Shell>| {
        this.restore_project(project_index, window, cx);
    };
    let restore = ("sidebar-project-restore", project_index);
    let row = away_row(
        shape,
        (None, name),
        (pick, (restore, back)),
        (selected, look),
        cx,
    );
    pill(div(), look).flex().flex_col().child(row)
}

/// The worktree at `(project_index, branch_index)`, titled `title`, that another window holds
/// whole, as its row in the main window's sidebar ([`away_row`]), its tabs not listed.
fn away_branch(
    (project_index, branch_index): (usize, usize),
    title: gpui_kit::SharedString,
    selected: bool,
    look: Look,
    cx: &Context<Shell>,
) -> Stateful<Div> {
    let id = project_index * 100 + branch_index;
    let shape = (row_shape(("sidebar-branch", id)).rounded(px(ROUNDED)))
        .debug_selector(move || format!("sidebar-branch-away-{project_index}-{branch_index}"));
    let pick = move |this: &mut Shell, cx: &mut Context<Shell>| {
        let by = this.win;
        this.shared.update(cx, |shared, cx| {
            (shared.workspace).select_branch(by, project_index, branch_index);
            cx.notify();
        });
    };
    let back = move |this: &mut Shell, window: &mut Window, cx: &mut Context<Shell>| {
        this.restore_worktree((project_index, branch_index), window, cx);
    };
    let restore = ("sidebar-branch-restore", id);
    let icon = Some(icon(IconName::GitBranch, 13.).into_any_element());
    away_row(
        shape,
        (icon, title),
        (pick, (restore, back)),
        (selected, look),
        cx,
    )
}

/// What another window holds whole, a project or a worktree, as its row in the main window's
/// sidebar (`shell/torn.rs`): `shape`, lit while `selected`, dimmed, `icon` before its title, and
/// at its end the button that brings it back here (`back`). Picked, `pick` selects it, and the
/// window shows in its place that it's open in another window; it isn't dragged.
fn away_row(
    shape: Stateful<Div>,
    (icon, title): (Option<AnyElement>, gpui_kit::SharedString),
    (pick, (restore, back)): (
        impl Fn(&mut Shell, &mut Context<Shell>) + 'static,
        (
            (&'static str, usize),
            impl Fn(&mut Shell, &mut Window, &mut Context<Shell>) + 'static,
        ),
    ),
    (selected, look): (bool, Look),
    cx: &Context<Shell>,
) -> Stateful<Div> {
    (look.lit(shape, selected))
        .text_color(look.p.muted)
        .pr(px(ROW_END))
        .on_click(cx.listener(move |this, _, _, cx| pick(this, cx)))
        .children(icon.map(|icon| div().flex_shrink_0().opacity(AWAY).child(icon)))
        .child(ellipsized(title).flex_1().opacity(AWAY))
        .child(end_place().child(restore_button(restore, cx, back)))
}
