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

use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::component::Sizable as _;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, Axis, Context, Div, InteractiveElement as _, IntoElement, ParentElement as _,
    SharedString, StatefulInteractiveElement as _, Styled as _, Window, div, px,
};

use super::edge_fade::edge_fade;
use super::rows::{ROW_END, at_end, branch_tabs, end_place, sidebar_row, sign};
use super::{Look, ROUNDED, pill, shown_on_hover, tab_rows};
use crate::shell::noted;
use crate::hosts::Hosts;
use crate::model::{BranchUnit, Front, Project};
use crate::place::Key;
use crate::projects::{NewWorktreeIn, project_menu, worktree_menu};
use crate::settings;
use crate::shell::{moves, update_prompt};
use crate::shell::{
    List, Reorder, Shell, add_project_row, ellipsized, icon, icon_button, key_of,
    on_move, project_error, row_shape, sidebar_menu, with_menu,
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
    let front = shell.workspace.front();
    let look = Look::of(cx);
    let shared = Shared {
        look,
        tabs,
        shown: front.and_then(Front::checkout),
    };
    let projects = shell.space_projects(cx);
    let rows = if projects.is_empty() {
        let row = add_project_row("sidebar-add-project", look.p);
        noted(row.debug_selector(|| "sidebar-add-project".to_owned()), || {
            "sidebar-add-project".to_owned()
        })
        .into_any_element()
    } else {
        project_list(shell, projects, shared, window, cx).into_any_element()
    };
    let rows = (shell.carry(div(), cx))
        .flex_shrink_0()
        .flex()
        .flex_col()
        .child(rows);
    let unpinned = tabs.then(|| tab_rows::unpinned(shell, front.and_then(Front::loose), look, cx));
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
    let area = div()
        .id("sidebar")
        .debug_selector(|| "sidebar".to_owned())
        .flex_1()
        .min_h_0()
        .flex()
        .flex_col()
        .on_scroll(cx.listener(Shell::swipe));
    with_menu(area, |_, cx| sidebar_menu(cx))
        .children(address)
        .children(tabs.then(|| tab_rows::pinned(shell, look, cx)).flatten())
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
            let project = &shell.workspace.projects[project_index];
            let key = key_of(&project.key);
            let at = (place, key, project_index);
            (key, project_group(shell, at, project, shared, window, cx).into_any_element())
        })
        .collect();
    let on_drop = on_move(cx, move |this, from, to, cx| {
        this.move_project_among(&projects, from, to, cx);
    });
    let list = (List::Projects, Axis::Vertical, false);
    Reorder::rows(list, groups, shell.row_hand.clone(), px(tab_rows::GAP), on_drop)
}

/// A project's row, the `place`th listed and known by `key` as it moves, and, unless they're
/// folded away, its branches' rows, each dragged by its row to another place among them, the
/// order kept for the next launch: all of it on a pill of its own, as the pinned pages' tiles
/// are (`docs/sidebar.md` 10), which goes with it as it's dragged.
fn project_group(
    shell: &Shell,
    (place, key, project_index): (usize, u64, usize),
    project: &Project,
    shared: Shared,
    window: &mut Window,
    cx: &mut Context<Shell>,
) -> Div {
    let folded = settings::get(cx).is_folded(&project.key);
    let id = Rc::new(project.key.clone());
    let selected = (shell.workspace.active_project() == Some(project_index))
        .then_some(project.active_branch);
    let branches = if folded { &[][..] } else { &project.branches[..] };
    let rows: Vec<(u64, AnyElement)> = (branches.iter().enumerate())
        .map(|(branch_index, branch)| {
            let key = key_of(&branch.id);
            let at = (project_index, branch_index, key);
            let unit = (branch, selected == Some(branch_index));
            let prefix = shell.own_prefix((project_index, &branch.host), cx).map(str::to_owned);
            (key, branch_rows(shell, at, unit, prefix.as_deref(), shared, window, cx))
        })
        .collect();
    let on_drop = on_move(cx, move |this, from, to, cx| {
        this.move_worktree(project_index, from, to, cx);
    });
    let at = (place, key, project_index);
    pill(div(), shared.look)
        .flex()
        .flex_col()
        .gap_px()
        .child(project_row(shell, at, (project, &id, folded), shared.look, cx))
        .when_some(project.error().cloned(), |group, error| {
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
    (project, id, folded): (&Project, &Rc<Key>, bool),
    look: Look,
    cx: &mut Context<Shell>,
) -> impl IntoElement + use<> {
    let mark = folded.then(|| {
        let place = || format!("sidebar-project-{key}");
        sign(shell.project_activity(project, cx), place, look, cx)
    });
    let mark = (mark.flatten()).map(|mark| {
        let name = move || format!("sidebar-project-mark-{project_index}");
        at_end(mark.in_column().debug_selector(name), "sidebar-project")
    });
    let new_worktree = Some(project.key.clone()).map(|new| {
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
            ellipsized(project.name.clone())
                .debug_selector(move || format!("sidebar-project-name-{project_index}"))
                .flex_1(),
        )
        .pr(px(ROW_END))
        .child(
            end_place()
                .child(shown_on_hover(div(), "sidebar-project").children(new_worktree))
                .children(mark),
        );
    let row = shell.row_hand.lift(row, (List::Projects, key, place), Axis::Vertical);
    let here = project.here().map(|seat| seat.path.clone());
    let row = with_menu(row, move |_, cx| project_menu(&menu, here.as_deref(), cx));
    noted(row, move || format!("sidebar-project-{project_index}"))
}

/// A branch's row, what it says under it while its worktree moves (`moves::lines`), and, while
/// the tabs are in the sidebar, its tabs' rows under that (`rows::branch_tabs`), which go with it
/// as it's dragged.
fn branch_rows(
    shell: &Shell,
    at: (usize, usize, u64),
    branch: (&BranchUnit, bool),
    prefix: Option<&str>,
    shared: Shared,
    window: &mut Window,
    cx: &mut Context<Shell>,
) -> AnyElement {
    let tabs = (shared.tabs).then(|| {
        let drawn = (shared.shown, shared.look);
        branch_tabs(shell, at, branch.0, drawn, window, cx)
    });
    let tabs = tabs.flatten();
    let moving = moves::lines(branch.0, (at.0, at.1), shared.look.p, cx);
    let row = branch_row(shell, at, (branch, tabs.is_some()), prefix, shared, cx);
    if tabs.is_none() && moving.is_none() {
        return row.into_any_element();
    }
    let rows = div().flex().flex_col().child(row).children(moving);
    rows.children(tabs).into_any_element()
}

/// A branch's row, one step in from its project's, the `branch_index`th of its project's and known
/// by `key` as it moves, `selected` or not, lit as selected unless its tabs are `listed` under it,
/// where the one shown is, and saying what goes on in it but for what they say, its title leaving off the prefix the person's own
/// branches carry in its project. On another host it says after its branch, as quietly as
/// "checkout", the host's name and how its link stands while it isn't online (`Hosts::on_row`,
/// `docs/hosts.md` 6.1). Short of room, "checkout" gives way first, then the host's name, which
/// tells two main checkouts apart, then the branch's name, as how the link stands and its mark at
/// the end keep their places. Clicked with the tabs on the top rail it's selected; with them in
/// the sidebar its tabs collapse or come back (`BranchUnit::toggle_collapsed`), kept with the
/// window for the next launch, and nothing's selected: a tab picked selects its branch
/// (`docs/layout.md`, Sidebar). A branch with no tab has none to collapse, and is selected
/// wherever the tabs are.
/// Dragged, it goes to another place among them.
fn branch_row(
    shell: &Shell,
    (project_index, branch_index, key): (usize, usize, u64),
    ((branch, selected), listed): ((&BranchUnit, bool), bool),
    prefix: Option<&str>,
    shared: Shared,
    cx: &mut Context<Shell>,
) -> impl IntoElement + use<> {
    let (look, tabs) = (shared.look, shared.tabs);
    let p = look.p;
    let seat = branch.seat();
    let (activity, waiting) = shell.checkout_status(&seat, listed, cx);
    let place = || format!("sidebar-branch-{}", branch.id);
    let mark = sign(activity, place, look, cx).map(|mark| {
        let name = move || format!("sidebar-branch-mark-{project_index}-{branch_index}");
        mark.in_column().debug_selector(name)
    });
    let id = ("sidebar-branch", project_index * 100 + branch_index);
    let shape = row_shape(id).rounded(px(ROUNDED)).pr(px(ROW_END));
    let row = look.lit(shape, selected && !listed);
    let row = {
        let (weak, is_main, at) = (cx.weak_entity(), branch.is_main(), branch.id.clone());
        with_menu(row, move |_, cx| {
            let held = weak.update(cx, |shell, cx| {
                shell.ask_moves(&at, cx);
                (shell.has_terminals(&seat), shell.move_to(&at, cx))
            });
            let (terminals, move_to) = held.unwrap_or_default();
            worktree_menu((&at, &seat), is_main, terminals, move_to)
        })
    };
    let quiet = |words: SharedString| ellipsized(words).text_xs().text_color(p.muted);
    let title = ellipsized(branch.title(prefix))
        .debug_selector(move || format!("sidebar-branch-title-{project_index}-{branch_index}"));
    let host = Hosts::global(cx).on_row(&branch.host);
    let after_name = host.name.is_some().then_some("·");
    let checkout = branch.is_main().then(|| {
        let place = move || format!("sidebar-branch-checkout-{project_index}-{branch_index}");
        gap_before(quiet("checkout".into()).debug_selector(place))
    });
    let name = host.name.map(|name| {
        let place = move || format!("sidebar-branch-host-{project_index}-{branch_index}");
        kept(gap_before(quiet(name).debug_selector(place)))
    });
    let after = div().flex().items_center().min_w_0().children(checkout).children(name);
    let words = div().flex().items_center().min_w_0().child(kept(title)).child(after);
    let link = host.link.map(|link| {
        let place = move || format!("sidebar-branch-link-{project_index}-{branch_index}");
        (div().flex().flex_shrink_0().gap_2().text_xs().text_color(p.muted))
            .children(after_name)
            .child(link)
            .debug_selector(place)
    });
    let row = row
        .debug_selector(move || format!("sidebar-branch-{project_index}-{branch_index}"))
        .when(!selected, |row| row.text_color(p.muted))
        .on_click(cx.listener(move |this, _, _, cx| {
            let unit = this.workspace.unit_mut(project_index, branch_index);
            let folded = tabs && unit.is_some_and(BranchUnit::toggle_collapsed);
            if !folded {
                this.workspace.select_branch(project_index, branch_index);
            }
            cx.notify();
        }));
    let list = (List::Worktrees(project_index), key, branch_index);
    let row = shell.row_hand.lift(row, list, Axis::Vertical);
    row.child(
        div()
            .debug_selector(move || format!("sidebar-branch-icon-{project_index}-{branch_index}"))
            .flex_shrink_0()
            .child(icon(IconName::GitBranch, 13.)),
    )
    .child(words)
    .children(link)
    .when(waiting > 0, |row| {
        row.child(crate::terminals::waiting_badge(waiting, p))
    })
    .child(div().flex_1())
    .children(mark.map(|mark| end_place().child(mark)))
}

/// `word`, keeping its room on its line while what's beside it gives way, and ellipsized only when
/// it alone is wider than the line.
fn kept(word: Div) -> Div {
    word.flex_shrink_0().max_w_full()
}

/// `word` after the gap before it, which goes with it as it gives way.
fn gap_before(word: Div) -> Div {
    (div().flex().items_center().min_w_0())
        .child(div().w_2().flex_shrink_0())
        .child(word)
}
