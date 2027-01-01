//! A branch's rows in the sidebar, under its project's (`projects.rs`): its row, a header as the
//! apps head a worktree, what it says under it while its worktree moves or its container is
//! made, and its tabs' rows under that while the tabs are in the sidebar; and the words its row
//! says after its host's glyph, its title, "checkout" on a main checkout and its host's, each
//! giving way in turn when short of room.

use std::rc::Rc;

use gpui_kit::component::native_menu::NativeMenu;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, Axis, Context, Div, ElementId, FontWeight, InteractiveElement as _,
    IntoElement, MouseButton, MouseDownEvent, ParentElement as _, Pixels, SharedString, Stateful,
    StatefulInteractiveElement as _, Styled as _, TextStyle, Window, div, px,
};
use koyo_gateway_control::System;

use super::super::elements::{QUIET, QUIET_GAP, gap_before, kept, link_said, quiet};
use super::away::away_branch;
use super::projects::Shared;
use super::rows::{AWAY, branch_tabs, sign};
use super::{INSET, Look, ROUNDED, badge, fold_chevron};
use crate::hosts::{Hosts, OnRow};
use crate::model::{BranchUnit, Spot};
use crate::place::{Key, WorktreeId};
use crate::projects::{NewWorktreeIn, worktree_menu};
use crate::shell::{
    List, NewBrowserIn, NewChatIn, NewEditorIn, NewTerminalIn, Row, RowInHand, Shell, containers, cut_to_fit, moves,
    row_shape, with_menu,
};
use crate::symbol::symbol;
use crate::theme::{self, on_mac};

/// What a main checkout's row says after its branch.
const CHECKOUT: &str = "checkout";

/// A branch's header, how far in from its end what's there is, and its title's size.
const HEADER: f32 = on_mac(40.);
const HEADER_END: f32 = on_mac(9.);
const TITLE: f32 = on_mac(16.);
/// Its host's glyph, in a column as wide as a tab's badge, so its title starts where theirs do,
/// the gap after the column, and the gap between its title and what it says after it.
const HOST_GLYPH: f32 = on_mac(14.);
const GLYPH_GAP: f32 = on_mac(8.5);
const SIGN_GAP: f32 = on_mac(8.5);
/// How strong the glyph of a host that isn't online is.
const OFFLINE: f32 = 0.5;
/// The buttons at its end, the + and the chevron, each as wide as this and as high as it, and
/// the +'s glyph.
const BUTTON: f32 = on_mac(30.);
const PLUS: f32 = on_mac(15.2);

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
        let (size, gap) = (px(QUIET), px(QUIET_GAP));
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
    let fold = shared.tabs.then(|| folds(shell, (at.0, at.1), cx)).flatten();
    let shown = (selected, tabs.is_some(), fold);
    let row = branch_row(shell, at, shown, prefix, shared, (window, cx));
    let torn = shell.row_hand.torn() == Some(at.2);
    let rows = div().flex().flex_col().child(row).children(moving).children(making);
    (rows.children(tabs))
        .when(torn, |rows| rows.opacity(AWAY))
        .into_any_element()
}

/// Whether the tabs of the branch at `(project, branch)` fold away under its header, while the
/// tabs are in the sidebar, and they're folded: none while it lists none in this window, which
/// has nothing to fold.
fn folds(shell: &Shell, (project, branch): (usize, usize), cx: &App) -> Option<bool> {
    let workspace = &shell.shared.read(cx).workspace;
    let unit = &workspace.projects[project].branches[branch];
    let lists = |tab| workspace.shows(shell.win, Spot::Checkout(project, branch, tab));
    (0..unit.tabs().len()).any(lists).then(|| unit.is_collapsed())
}

/// A branch's header, the `branch_index`th of its project's and known by `key` as it moves,
/// `selected` or not, lit as selected unless its tabs are `listed` under it, where the one shown
/// is: as the apps head a worktree, its host's glyph, dimmed while the host isn't online, then
/// its title, as quiet as the glyph, leaving off the prefix the person's own branches carry in
/// its project, then what goes on in it but for what its tabs say; at its end its + (`new_menu`)
/// and, while its tabs fold away under it, its chevron (`fold`). On another host it says after
/// its branch, as quietly as "checkout", the host's name and how its link stands while it isn't
/// online (`Hosts::on_row`, `docs/hosts.md` 6.1), giving way in turn when short of room
/// (`branch_words`). Clicked with the tabs on the top rail it's selected; with them in the
/// sidebar its tabs collapse or come back (`BranchUnit::toggle_collapsed`), kept with the window
/// for the next launch, and nothing's selected: a tab picked selects its branch
/// (`docs/layout.md`, Sidebar). A branch with no tab has none to collapse, and is selected
/// wherever the tabs are. Dragged, it goes to another place among them.
fn branch_row(
    shell: &Shell,
    (project_index, branch_index, key): (usize, usize, u64),
    (selected, listed, fold): (bool, bool, Option<bool>),
    prefix: Option<&str>,
    shared: Shared,
    (window, cx): (&mut Window, &mut Context<Shell>),
) -> impl IntoElement + use<> {
    let (look, tabs) = (shared.look, shared.tabs);
    let model = shell.shared.read(cx);
    let project = &model.workspace.projects[project_index];
    let branch = &project.branches[branch_index];
    let (worktree, seat) = (branch.id.clone(), branch.seat());
    let (is_main, restart) = (branch.is_main(), branch.container.is_some());
    let held = RowInHand {
        row: Row::Worktree(Rc::new(worktree.clone())),
        name: branch.title(prefix),
    };
    let host = Hosts::global(cx).on_row(&branch.host);
    let glyph = host_glyph(&host, (project_index, branch_index));
    let words = branch_words(branch, (project_index, branch_index), (prefix, shared), host);
    let new = new_button((project_index, branch_index), (&worktree, &project.key), look);
    let (activity, waiting) = model.checkout_status(&seat, listed, cx);
    let place = || format!("sidebar-branch-{worktree}");
    let mark = sign(activity, place, look, cx).map(|mark| {
        let name = move || format!("sidebar-branch-mark-{project_index}-{branch_index}");
        mark.in_line().debug_selector(name)
    });
    let fold = fold.map(|folded| {
        let chevron = fold_chevron(("sidebar-branch-fold", key), folded, window, cx);
        fold_button((project_index, branch_index), chevron, cx)
    });
    let id = ("sidebar-branch", project_index * 100 + branch_index);
    let row = look.lit(header(id), selected && !listed);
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
        .text_color(look.p.muted)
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
    let after = |element: Div| element.flex_shrink_0().ml(px(SIGN_GAP));
    row.child(glyph)
        .child(words)
        .when(waiting > 0, |row| {
            row.child(after(crate::terminals::waiting_badge(waiting, look.p)))
        })
        .children(mark.map(|mark| after(div()).child(mark)))
        .child(div().flex_1())
        .child(new)
        .children(fold)
}

/// A branch's header's shape, as the apps head a worktree: the row of one another window holds
/// too (`away.rs`).
pub(super) fn header(id: impl Into<ElementId>) -> Stateful<Div> {
    row_shape(id)
        .h(px(HEADER))
        .pl(px(INSET))
        .pr(px(HEADER_END))
        .gap_0()
        .rounded(px(ROUNDED))
}

/// The column at the head of a branch's header that `glyph` is in, as wide as a tab's badge,
/// and the gap after it, so the header's title starts where its tabs' titles do.
pub(super) fn glyph_column(glyph: Option<impl IntoElement>) -> Div {
    (div().w(px(badge::WIDTH)).mr(px(GLYPH_GAP)).flex_shrink_0().flex().items_center())
        .children(glyph)
}

/// A branch's `title` on its header, as large and as heavy as the apps set it, cut short to fit.
pub(super) fn titled(title: SharedString) -> Div {
    cut_to_fit(title).text_size(px(TITLE)).font_weight(FontWeight::SEMIBOLD)
}

/// The glyph at the head of the header of the branch at `(project, branch)`, of the system its
/// host runs, as the apps show a host: a laptop for a Mac, a server for Linux, dimmed while the
/// host isn't online; none for a host the pool doesn't list (`glyph_column`).
fn host_glyph(host: &OnRow, (project, branch): (usize, usize)) -> Div {
    let glyph = host.system.map(|system| match system {
        System::MacOs => "laptopcomputer",
        System::Linux => "server.rack",
        System::Ios => "iphone",
    });
    let strength = if host.link.is_some() { OFFLINE } else { 1. };
    glyph_column(glyph.map(|glyph| symbol(glyph, HOST_GLYPH)))
        .debug_selector(move || format!("sidebar-branch-icon-{project}-{branch}"))
        .opacity(strength)
}

/// What a branch's + offers: a terminal, a chat or a page in a tab of its own on the worktree
/// `at`, or its Editor, the worktree selected for it; or another worktree of its `project`.
fn new_menu(at: &WorktreeId, project: &Key) -> NativeMenu {
    NativeMenu::new()
        .menu("New Terminal", Box::new(NewTerminalIn(at.clone())))
        .menu("New Chat", Box::new(NewChatIn(at.clone())))
        .menu("New Browser", Box::new(NewBrowserIn(at.clone())))
        .menu("Editor", Box::new(NewEditorIn(at.clone())))
        .separator()
        .menu("New Worktree", Box::new(NewWorktreeIn(project.clone())))
}

/// The + at the end of the header of the branch at `(project, branch)`, the worktree `at` of
/// `of`, brightening under the pointer: pressed, it opens what it offers (`new_menu`), leaving
/// the header as it was.
fn new_button(
    (project, branch): (usize, usize),
    (at, of): (&WorktreeId, &Key),
    look: Look,
) -> Stateful<Div> {
    let (text, at, of) = (look.p.text, at.clone(), of.clone());
    end_button(("sidebar-branch-new", project * 100 + branch))
        .debug_selector(move || format!("sidebar-branch-new-{project}-{branch}"))
        .hover(move |button| button.text_color(text))
        .child(symbol("plus.circle", PLUS))
        .on_mouse_down(MouseButton::Left, move |event: &MouseDownEvent, window, cx| {
            cx.stop_propagation();
            new_menu(&at, &of).show(event.position, window, cx);
        })
        .on_click(|_, _, cx| cx.stop_propagation())
}

/// The chevron at the end of the header of the branch at `(project, branch)`: clicked, its tabs
/// collapse or come back, as a click on the header does with the tabs in the sidebar.
fn fold_button(
    (project, branch): (usize, usize),
    chevron: impl IntoElement,
    cx: &Context<Shell>,
) -> Stateful<Div> {
    end_button(("sidebar-branch-fold-button", project * 100 + branch))
        .debug_selector(move || format!("sidebar-branch-fold-{project}-{branch}"))
        .child(chevron)
        .on_click(cx.listener(move |this, _, _, cx| {
            cx.stop_propagation();
            this.shared.update(cx, |shared, cx| {
                if let Some(unit) = shared.workspace.unit_mut(project, branch) {
                    unit.toggle_collapsed();
                }
                cx.notify();
            });
        }))
}

/// A button at the end of a branch's header, known by `id`: as high as the header, what's in it
/// centred.
fn end_button(id: (&'static str, usize)) -> Stateful<Div> {
    div()
        .id(id)
        .w(px(BUTTON))
        .h(px(HEADER))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
}

/// What the row of `branch`, the `branch_index`th of project `project_index`'s, says after its
/// glyph, its title leaving off `prefix`: its title, then quietly "checkout" on a main checkout,
/// its `host`'s name and how the host's link stands. Short of room, "checkout" gives way first,
/// cut, then gone with the gap before it once it has less room than its first letter: the
/// words after the title wrap it onto a line of their own, below the row and out of sight, and
/// its room goes to what's after it (`Checkout`). Then the host's name gives way, then how the
/// link stands, then the title.
fn branch_words(
    branch: &BranchUnit,
    (project_index, branch_index): (usize, usize),
    (prefix, shared): (Option<&str>, Shared),
    host: OnRow,
) -> Div {
    let p = shared.look.p;
    let title = titled(branch.title(prefix))
        .debug_selector(move || format!("sidebar-branch-title-{project_index}-{branch_index}"));
    let after_name = host.name.is_some().then_some("·");
    let name = host.name.map(|name| {
        let place = move || format!("sidebar-branch-host-{project_index}-{branch_index}");
        gap_before(quiet(name, p).debug_selector(place))
    });
    let link = host.link.map(|link| {
        let place = move || format!("sidebar-branch-link-{project_index}-{branch_index}");
        let link = (div().min_w_0().flex().items_center().gap(px(QUIET_GAP)))
            .text_size(px(QUIET))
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
