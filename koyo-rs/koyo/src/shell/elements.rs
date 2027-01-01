//! The pieces the window and its sidebars are drawn from: buttons on the glass, rows, the + that
//! opens a new tab, the + that opens an unpinned page, and the grab strip that resizes a panel.

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonCustomVariant, ButtonVariants as _};
use gpui_kit::component::{Disableable as _, Icon};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Action, App, AppContext as _, Bounds, Context, Div, ElementId, Entity, Hsla,
    InteractiveElement as _, IntoElement, MouseButton, MouseDownEvent, ParentElement as _, Pixels,
    Render, SharedString, Stateful, StatefulInteractiveElement as _, Styled, Window, div, px,
};

use super::Shell;
use super::checklist::{self, Scale};
use crate::checklist::Line;
use crate::launcher::{NewTab, NewUnpinnedPage};
use crate::pane::sized_close_button;
use crate::projects::AddProject;
use crate::theme::{self, Palette, on_mac};

/// The + that opens the launcher (`docs/new-tab.md`), for a tab on the selected branch unit.
pub fn new_tab_button(id: impl Into<ElementId>, cx: &App) -> Button {
    glass_button(id, IconName::Plus, cx)
        .tooltip_with_action("New tab", &NewTab, None)
        .on_click(|_, window, cx| window.dispatch_action(Box::new(NewTab), cx))
}

/// What the + after the unpinned pages says it does, on the rail and in the sidebar.
pub const NEW_PAGE: &str = "New unpinned page";

/// The + after the unpinned pages on the top rail, which opens the launcher for one, a browser page
/// only, whatever tab is shown (`docs/layout.md`). In the sidebar it's a row
/// (`sidebar::unpinned::new_tab`).
pub fn new_page_button(id: &'static str, cx: &App) -> Button {
    action_button(id, IconName::Plus, NEW_PAGE, NewUnpinnedPage, cx)
}

/// Empty rail space that moves the window, since the app owns titlebar dragging.
pub(super) fn drag_area(id: &'static str) -> Stateful<Div> {
    div()
        .id(id)
        .h_full()
        .on_mouse_down(MouseButton::Left, |event: &MouseDownEvent, window, _| {
            if event.click_count == 2 {
                window.titlebar_double_click();
            } else {
                window.start_window_move();
            }
        })
}

pub fn icon_button(
    id: impl Into<ElementId>,
    icon: IconName,
    tooltip: impl Into<SharedString>,
    cx: &App,
) -> Button {
    glass_button(id, icon, cx).tooltip(tooltip)
}

/// An icon button that dispatches `action`; its tooltip shows the action's keybinding.
pub fn action_button(
    id: &'static str,
    icon: IconName,
    tooltip: impl Into<SharedString>,
    action: impl Action,
    cx: &App,
) -> Button {
    glass_button(id, icon, cx)
        .tooltip_with_action(tooltip, &action, None)
        .on_click(move |_, window, cx| window.dispatch_action(action.boxed_clone(), cx))
}

/// An icon on the glass, shaded from the palette rather than gpui-component's opaque theme, so
/// hovering, pressing and selecting it tint it the way they tint the sidebar's rows.
fn glass_button(id: impl Into<ElementId>, icon: IconName, cx: &App) -> Button {
    glass(id, theme::palette(cx).text, cx).icon(icon)
}

/// A button on the glass with whatever it's given to show, in `foreground`.
pub fn glass(id: impl Into<ElementId>, foreground: Hsla, cx: &App) -> Button {
    let p = theme::palette(cx);
    Button::new(id).custom(
        ButtonCustomVariant::new(cx)
            .foreground(foreground)
            .hover(p.hover)
            .active(p.selected),
    )
}

/// The button a choice leans to, filled in the text's colour: the one any theme reads on, in either
/// appearance, with or without a colour picked. Whether it's `enabled` is said here, as the fill
/// is laid over what the kit draws, which at rest keeps a fifth of a custom button's colour, and
/// would be laid over how it draws a disabled one too.
pub fn solid(id: impl Into<ElementId>, enabled: bool, cx: &App) -> Button {
    let p = theme::palette(cx);
    let button = Button::new(id).disabled(!enabled).custom(
        ButtonCustomVariant::new(cx)
            .color(p.text)
            .foreground(p.on_text)
            .hover(p.text.opacity(0.85))
            .active(p.text.opacity(0.75)),
    );
    if enabled { button.bg(p.text) } else { button }
}

/// A button that's its words alone, `label` in the accent and underlined under the pointer, as a
/// worktree's row offers **Try Again** under what it says.
pub fn text_button(id: impl Into<ElementId>, label: &'static str, p: Palette) -> Stateful<Div> {
    crate::button::bare(id)
        .text_color(p.accent)
        .cursor_pointer()
        .hover(Styled::underline)
        .child(label)
}

pub fn icon(name: IconName, size: f32) -> Icon {
    Icon::new(name).size(px(size))
}

/// A selectable row: highlighted when selected, tinted on hover otherwise.
pub fn row(id: impl Into<ElementId>, selected: bool, p: Palette) -> Stateful<Div> {
    selectable(row_shape(id), selected, (p.selected, p.hover))
}

/// How far in from a row's edge what's in it starts: every row's, in the sidebar a project's, a
/// branch's, a tab's and an unpinned page's at its depth (`inset`).
const ROW_INSET: f32 = 8.;

/// A row's shape, without what the pointer does to it: a row high, rounded, what's in it in a
/// line.
pub fn row_shape(id: impl Into<ElementId>) -> Stateful<Div> {
    div()
        .id(id)
        .h(px(theme::ROW_HEIGHT))
        .flex_shrink_0()
        .px(px(ROW_INSET))
        .flex()
        .items_center()
        .gap_2()
        .rounded(px(6.))
        .text_sm()
}

/// `row` under the pointer, as a selectable row is: `lit` when `selected`, tinted `hover` under
/// the pointer otherwise.
pub fn selectable(row: Stateful<Div>, selected: bool, (lit, hover): (Hsla, Hsla)) -> Stateful<Div> {
    row.cursor_pointer()
        .when(selected, |row| row.bg(lit))
        .when(!selected, |row| row.hover(|style| style.bg(hover)))
}

/// The × that closes the tab at `(project, branch, tab)` without selecting it, asking first
/// whether its pages and running programs may go, `glyph` wide.
pub fn tab_close_button(
    id: impl Into<ElementId>,
    (project, branch, tab): (usize, usize, usize),
    glyph: f32,
    p: Palette,
    cx: &Context<Shell>,
) -> Stateful<Div> {
    let at = (project, branch, tab);
    sized_close_button(id, glyph, p).on_click(cx.listener(move |this, _, window, cx| {
        cx.stop_propagation();
        this.close_tab_at(at, window, cx);
    }))
}

/// The × that closes pane `id` alone, out of its split, `name` naming it beside the pane,
/// `glyph` wide. Pressed, it doesn't take up what it's on.
pub fn pane_close_button(
    name: &'static str,
    id: u64,
    glyph: f32,
    p: Palette,
    cx: &Context<Shell>,
) -> Stateful<Div> {
    let button = sized_close_button((name, id), glyph, p)
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());
    closes_pane(button, name, id, cx)
}

/// `button`, `name` naming it beside pane `id`, made what closes that pane: out of its split
/// or with its tab, asking first whether its pages may go.
pub fn closes_pane(
    button: Stateful<Div>,
    name: &'static str,
    id: u64,
    cx: &Context<Shell>,
) -> Stateful<Div> {
    button.debug_selector(move || format!("{name}-{id}")).on_click(cx.listener(
        move |this, _, window, cx| {
            cx.stop_propagation();
            this.close_pane(id, window, cx);
        },
    ))
}

pub fn section_label(p: Palette) -> Div {
    div()
        .h(px(24.))
        .px_2()
        .flex()
        .items_center()
        .gap_2()
        .text_xs()
        .text_color(p.muted)
}

/// The row that adds a first project, where a sidebar would list them.
pub fn add_project_row(id: &'static str, p: Palette) -> Stateful<Div> {
    row(id, false, p)
        .text_color(p.muted)
        .on_click(|_, window, cx| {
            window.dispatch_action(Box::new(AddProject), cx);
        })
        .child(crate::symbol::symbol("folder.badge.plus", 14.))
        .child("Add project")
}

/// `element`, noting where it's drawn as `name` says, for a visual check to find it and press it
/// there (`crate::visual::noting`).
#[cfg(feature = "visual-check")]
pub fn noted<E: gpui_kit::base::ElementExt>(element: E, name: impl FnOnce() -> String) -> E {
    element.on_prepaint(crate::visual::noting(name()))
}

/// `element` as it is: only a visual check notes where things are drawn.
#[cfg(not(feature = "visual-check"))]
pub fn noted<E>(element: E, _: impl FnOnce() -> String) -> E {
    element
}

/// Why a project's worktrees could not be read, under its name.
pub fn project_error(error: SharedString, p: Palette) -> Div {
    div()
        .px_2()
        .py_1()
        .text_xs()
        .text_color(p.danger)
        .child(error)
}

/// What hears where an element's children are, as `on_children_prepainted` says it once they're
/// laid out: `kept` keeps what `of` measures of the first, for what's laid out before it to make
/// room by, a frame late.
pub(super) fn measures(
    kept: Entity<Pixels>,
    of: impl Fn(Option<&Bounds<Pixels>>) -> Pixels,
) -> impl Fn(Vec<Bounds<Pixels>>, &mut Window, &mut App) {
    move |children, _, cx| {
        let measured = of(children.first());
        if measured != *kept.read(cx) {
            let kept = kept.clone();
            cx.defer(move |cx| {
                kept.update(cx, |kept, cx| {
                    *kept = measured;
                    cx.notify();
                });
            });
        }
    }
}

/// `text` on one line, fading out where its room ends.
pub fn cut_to_fit(text: impl IntoElement) -> Div {
    div().min_w_0().overflow_hidden().child(crate::cut::faded(text))
}

/// The size of what a row or a tab says quietly after its title: a branch's "checkout", its
/// host's name, and how its host's link stands.
pub(super) const QUIET: f32 = on_mac(14.5);
/// The gap before each of those words, which goes with it as it gives way (`gap_before`).
pub(super) const QUIET_GAP: f32 = on_mac(9.5);

/// `word`, keeping its room on its line while what's beside it gives way, and cut only when it
/// alone is wider than the line.
pub(super) fn kept(word: Div) -> Div {
    word.flex_shrink_0().max_w_full()
}

/// `words` as a row or a tab says them quietly after its title, cut short to fit.
pub(super) fn quiet(words: impl IntoElement, p: Palette) -> Div {
    cut_to_fit(words).text_size(px(QUIET)).text_color(p.muted)
}

/// How a worktree's host's link stands, `said`, as a row or a tab says it quietly after its
/// title: its words cut short to fit, beside a spinner while the host is being reached again.
pub(super) fn link_said(said: &Line, p: Palette) -> Div {
    let words = quiet(said.words.clone(), p);
    let Some(mark) = said.mark else {
        return words;
    };
    let mark = div().flex_shrink_0().child(checklist::mark(mark, Scale::Small.mark(), p));
    (div().min_w_0().flex().items_center().gap(px(QUIET_GAP)))
        .child(mark)
        .child(words)
}

/// `word` after the gap before it, which goes with it as it gives way.
pub(super) fn gap_before(word: Div) -> Div {
    (div().flex().items_center().min_w_0())
        .child(div().w(px(QUIET_GAP)).flex_shrink_0())
        .child(word)
}

/// A grab strip down the side of a panel, which must be `relative`, dragging `payload` so the
/// drag says which panel it resizes: the sidebar's, or a terminal's activity panel's. Place it on
/// the panel's left or right edge.
pub fn resize_handle<T: Render + Clone>(id: &'static str, payload: T) -> Stateful<Div> {
    div()
        .id(id)
        .debug_selector(|| id.to_owned())
        .absolute()
        .top_0()
        .bottom_0()
        .w(px(6.))
        .cursor_col_resize()
        .on_drag(payload, |payload, _, _, cx| {
            let payload = payload.clone();
            cx.new(|_| payload)
        })
}

/// `element` unseen until the pointer's on its `group`, a row's: a row's × and buttons.
pub fn shown_on_hover<E: gpui_kit::InteractiveElement + Styled>(
    element: E,
    group: impl Into<SharedString>,
) -> E {
    element
        .opacity(0.)
        .group_hover(group, |style| style.opacity(1.))
}

/// The place at a row's end, as wide as a row's button, where what's in it is centred: so what
/// the rows say there, and their buttons, are in one column.
pub fn end_place() -> Div {
    div()
        .relative()
        .size(px(crate::pane::ROW_BUTTON))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
}

/// `sign` at the end of a row of `group`, in the place of what shows there under the pointer, a
/// tab's × or a project's New worktree button, which it leaves to that while the pointer's on
/// the row. Only a chat or a terminal has something to say.
pub fn at_end(sign: Div, group: &'static str) -> Div {
    div()
        .absolute()
        .inset_0()
        .flex()
        .items_center()
        .justify_center()
        .group_hover(group, Styled::invisible)
        .child(sign)
}
