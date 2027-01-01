//! What another window holds whole, a project or a worktree, as its row in the sidebar of a window
//! it was torn off (`shell/torn.rs`): its name or header as the window's own show them, dimmed,
//! saying no more of what it holds, and where it comes back to that window, with the button that
//! brings it back at its end.

use gpui_kit::{
    Context, Div, InteractiveElement as _, ParentElement as _, Stateful,
    StatefulInteractiveElement as _, Styled as _, Window, div, px,
};

use super::branches::{glyph_column, header, titled};
use super::projects::{named, title_row};
use super::rows::{AWAY, ROW_END, restore_button};
use super::Look;
use crate::shell::Shell;
use crate::shell::end_place;
use crate::symbol::symbol;
use crate::theme::on_mac;

/// The project at `project_index`, named `name`, that another window holds, as its row in the
/// sidebar ([`away_row`]), its worktrees not listed.
pub(super) fn away_project(
    (project_index, name): (usize, gpui_kit::SharedString),
    selected: (bool, bool),
    look: Look,
    cx: &Context<Shell>,
) -> Div {
    let shape = title_row(("sidebar-project", project_index))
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
        shape.text_color(look.p.text),
        (None, named(name)),
        (pick, (restore, back)),
        (selected, look),
        cx,
    );
    div().flex().flex_col().child(row)
}

/// The worktree at `(project_index, branch_index)`, titled `title`, that another window holds
/// whole, as its row in the sidebar ([`away_row`]), its tabs not listed.
pub(super) fn away_branch(
    (project_index, branch_index): (usize, usize),
    title: gpui_kit::SharedString,
    selected: (bool, bool),
    look: Look,
    cx: &Context<Shell>,
) -> Stateful<Div> {
    let id = project_index * 100 + branch_index;
    let shape = (header(("sidebar-branch", id)).text_color(look.p.muted))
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
    let glyph = Some(glyph_column(Some(symbol("arrow.triangle.branch", on_mac(14.5)))));
    away_row(
        shape,
        (glyph, titled(title)),
        (pick, (restore, back)),
        (selected, look),
        cx,
    )
}

/// What another window holds whole, a project or a worktree, as its row in the sidebar
/// (`shell/torn.rs`): `shape`, lit while selected, dimmed, `glyph` before its `title`, and at its
/// end, where it `restores` here, the button that brings it back (`back`). Picked, `pick`
/// selects it, and the window shows in its place that it's open in another window; it isn't
/// dragged.
fn away_row(
    shape: Stateful<Div>,
    (glyph, title): (Option<Div>, Div),
    (pick, (restore, back)): (
        impl Fn(&mut Shell, &mut Context<Shell>) + 'static,
        (
            (&'static str, usize),
            impl Fn(&mut Shell, &mut Window, &mut Context<Shell>) + 'static,
        ),
    ),
    ((selected, restores), look): ((bool, bool), Look),
    cx: &Context<Shell>,
) -> Stateful<Div> {
    let restore = restores.then(|| end_place().child(restore_button(restore, cx, back)));
    (look.lit(shape, selected))
        .pr(px(ROW_END))
        .on_click(cx.listener(move |this, _, _, cx| pick(this, cx)))
        .children(glyph.map(|glyph| glyph.opacity(AWAY)))
        .child(title.flex_1().opacity(AWAY))
        .children(restore)
}
