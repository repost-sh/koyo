//! A branch's rows in the sidebar, under its project's (`projects.rs`): its row, what it says
//! under it while its worktree moves or its container is made, and its tabs' rows under that
//! while the tabs are in the sidebar; and the words its row says after its glyph, its title,
//! "checkout" on a main checkout and its host's, each giving way in turn when short of room.

use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, Axis, Context, Div, InteractiveElement as _, IntoElement, ParentElement as _,
    Pixels, StatefulInteractiveElement as _, Styled as _, TextStyle, Window, div, px,
};

use super::super::elements::{QUIET, QUIET_GAP, gap_before, kept, link_said, quiet};
use super::ROUNDED;
use super::away::away_branch;
use super::projects::Shared;
use super::rows::{AWAY, ROW_END, branch_tabs, end_place, sign};
use crate::hosts::Hosts;
use crate::model::BranchUnit;
use crate::projects::worktree_menu;
use crate::shell::{
    List, Row, RowInHand, Shell, containers, cut_to_fit, icon, moves, row_shape, with_menu,
};
use crate::theme;

/// What a main checkout's row says after its branch.
const CHECKOUT: &str = "checkout";

/// How wide "checkout" is drawn after a main checkout's branch, the gap before it included: in
/// full, and at least, as its first letter, the last its cut leaves. With less room than that it
/// shows nothing, so it gives its room up.
#[derive(Clone, Copy)]
pub(super) struct Checkout {
    pub(super) full: Pixels,
    pub(super) least: Pixels,
}

impl Checkout {
    /// "checkout" measured as the sidebar draws it, in the window's own text, before it's drawn.
    pub(super) fn measured(window: &Window, cx: &App) -> Self {
        let style = TextStyle {
            font_family: theme::fonts::interface(cx).into(),
            ..TextStyle::default()
        };
        let rem = window.rem_size();
        let (size, gap) = (QUIET.to_pixels(rem), QUIET_GAP.to_pixels(rem));
        let width = |text: &'static str| {
            let run = style.to_run(text.len());
            let shaped = window.text_system().shape_line(text.into(), size, &[run], None);
            gap + shaped.width.ceil()
        };
        Checkout {
            full: width(CHECKOUT),
            least: width(&CHECKOUT[..1]),
        }
    }
}

/// A branch's row, what it says under it while its worktree moves (`moves::lines`) or its
/// container is made (`containers::lines`), and, while the tabs are in the sidebar, its tabs'
/// rows under that (`rows::branch_tabs`), which go with it as it's dragged, dimmed where letting
/// go of it would tear it off into a window of its own (`shell/torn.rs`). Held by another window,
/// it's a dimmed row alone.
pub(super) fn branch_rows(
    shell: &Shell,
    at: (usize, usize, u64),
    selected: bool,
    prefix: Option<&str>,
    shared: Shared,
    window: &mut Window,
    cx: &mut Context<Shell>,
) -> AnyElement {
    let workspace = &shell.shared.read(cx).workspace;
    let holder = workspace.unit_holder(at.0, at.1);
    if holder.elsewhere_from(shell.win) {
        let title = workspace.projects[at.0].branches[at.1].title(prefix);
        let shown = (selected, workspace.comes_back_to(shell.win, holder));
        return away_branch((at.0, at.1), title, shown, shared.look, cx).into_any_element();
    }
    let tabs = (shared.tabs).then(|| {
        let drawn = (shared.shown, shared.look);
        branch_tabs(shell, at, drawn, window, cx)
    });
    let tabs = tabs.flatten();
    let (moving, making) = {
        let model = shell.shared.read(cx);
        let project = &model.workspace.projects[at.0];
        let unit = &project.branches[at.1];
        let p = shared.look.p;
        (
            moves::lines(unit, &project.name, (at.0, at.1), p, cx),
            containers::lines(unit, &project.name, (at.0, at.1), p),
        )
    };
    let row = branch_row(shell, at, (selected, tabs.is_some()), prefix, shared, cx);
    let torn = shell.row_hand.torn() == Some(at.2);
    let rows = div().flex().flex_col().child(row).children(moving).children(making);
    (rows.children(tabs))
        .when(torn, |rows| rows.opacity(AWAY))
        .into_any_element()
}

/// A branch's row, one step in from its project's, the `branch_index`th of its project's and known
/// by `key` as it moves, `selected` or not, lit as selected unless its tabs are `listed` under it,
/// where the one shown is, and saying what goes on in it but for what they say, its title leaving off the prefix the person's own
/// branches carry in its project. On another host it says after its branch, as quietly as
/// "checkout", the host's name and how its link stands while it isn't online (`Hosts::on_row`,
/// `docs/hosts.md` 6.1), giving way in turn when short of room (`branch_words`), as its mark at
/// the end keeps its place. Clicked with the tabs on the top rail it's selected; with them in
/// the sidebar its tabs collapse or come back (`BranchUnit::toggle_collapsed`), kept with the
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
    let (worktree, seat) = (branch.id.clone(), branch.seat());
    let (is_main, restart) = (branch.is_main(), branch.container.is_some());
    let held = RowInHand {
        row: Row::Worktree(Rc::new(worktree.clone())),
        name: branch.title(prefix),
    };
    let words = branch_words(branch, (project_index, branch_index), (prefix, shared), cx);
    let (activity, waiting) = model.checkout_status(&seat, listed, cx);
    let place = || format!("sidebar-branch-{worktree}");
    let mark = sign(activity, place, look, cx).map(|mark| {
        let name = move || format!("sidebar-branch-mark-{project_index}-{branch_index}");
        mark.in_column().debug_selector(name)
    });
    let id = ("sidebar-branch", project_index * 100 + branch_index);
    let shape = row_shape(id).rounded(px(ROUNDED)).pr(px(ROW_END));
    let row = look.lit(shape, selected && !listed);
    let row = {
        let (weak, at) = (cx.weak_entity(), worktree);
        with_menu(row, move |_, cx| {
            let asked = weak.update(cx, |shell, cx| {
                shell.ask_moves(&at, cx);
                let terminals = shell.shared.read(cx).has_terminals(&seat);
                (terminals, shell.move_to(&at, cx))
            });
            let (terminals, move_to) = asked.unwrap_or_default();
            worktree_menu((&at, &seat), is_main, terminals, restart, move_to)
        })
    };
    let row = row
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
    .child(words)
    .when(waiting > 0, |row| {
        row.child(crate::terminals::waiting_badge(waiting, p))
    })
    .child(div().flex_1())
    .children(mark.map(|mark| end_place().child(mark)))
}

/// What the row of `branch`, the `branch_index`th of project `project_index`'s, says after its
/// glyph, its title leaving off `prefix`: its title, then quietly "checkout" on a main checkout,
/// its host's name and how the host's link stands. Short of room, "checkout" gives way first,
/// cut, then gone with the gap before it once it has less room than its first letter: the
/// words after the title wrap it onto a line of their own, below the row and out of sight, and
/// its room goes to what's after it (`Checkout`). Then the host's name gives way, then how the
/// link stands, then the title.
fn branch_words(
    branch: &BranchUnit,
    (project_index, branch_index): (usize, usize),
    (prefix, shared): (Option<&str>, Shared),
    cx: &App,
) -> Div {
    let p = shared.look.p;
    let title = cut_to_fit(branch.title(prefix))
        .debug_selector(move || format!("sidebar-branch-title-{project_index}-{branch_index}"));
    let host = Hosts::global(cx).on_row(&branch.host);
    let after_name = host.name.is_some().then_some("·");
    let name = host.name.map(|name| {
        let place = move || format!("sidebar-branch-host-{project_index}-{branch_index}");
        gap_before(quiet(name, p).debug_selector(place))
    });
    let link = host.link.map(|link| {
        let place = move || format!("sidebar-branch-link-{project_index}-{branch_index}");
        let link = (div().min_w_0().flex().items_center().gap(QUIET_GAP))
            .text_size(QUIET)
            .text_color(p.muted)
            .children(after_name)
            .child(link_said(&link, p));
        kept(gap_before(link.debug_selector(place)))
    });
    let checkout = branch.is_main().then(|| {
        let place = move || format!("sidebar-branch-checkout-{project_index}-{branch_index}");
        let Checkout { full, least } = shared.checkout;
        let word = gap_before(quiet(CHECKOUT, p).debug_selector(place));
        word.h_full().flex_basis(least).flex_grow(1.).max_w(full)
    });
    let ends = kept(div().h_full().flex().items_center().children(name).children(link));
    let after = (div().h_full().min_w_0().flex().flex_row_reverse().flex_wrap())
        .justify_start()
        .overflow_hidden()
        .child(ends)
        .children(checkout);
    (div().h_full().min_w_0().flex().items_center())
        .child(kept(title))
        .child(after)
}
