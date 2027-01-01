//! The top rail (`docs/layout.md`, Tabs; `docs/sidebar.md` 1, 11): the pages that are no
//! checkout's, then the selected checkout's tabs: the pinned pages in a pill (`pinned.rs`), the
//! space's loose pages and the Settings tab as tabs (`unpinned.rs`) and their +, a hairline, and
//! the checkout's tabs, in the order the sidebar lists them from its head down. On a space switch
//! the rail's pieces that are the space's move with the sidebar's space (`docs/layout.md`): the
//! checkout's tabs, and the loose pages while each space has its own, each within its own place on
//! the rail, so none runs over what stays put (`sliding`). Each tab is as wide as its title has
//! it, up to a width of its own; with more than the rail has room for, they narrow to half that,
//! and past it they scroll along the rail after the pinned pages, which stay in sight (`strip`).
//! That's while **Tabs** puts the tabs on the top rail; with them in the sidebar there's no rail,
//! and the sidebar lists them all (`sidebar/tab_rows.rs`).

use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::component::Sizable as _;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, Axis, Context, Div, ElementId, Hsla, InteractiveElement as _, IntoElement,
    MouseButton, ParentElement as _, Stateful, StatefulInteractiveElement as _, Styled as _,
    Window, div, px,
};
use koyo_agent::activity::Attention;

use koyo_agent::work::Work;

use super::elements::pane_close_button;
use super::tab_face::Face;
use crate::chat::Sign;
use crate::hosts::Hosts;
use crate::model::{BranchUnit, Front, Spot, Tab, Win};
use crate::pane::{CLOSE, ROW_BUTTON};
use crate::shell::{
    Keep, Shared, Shell, cut_to_fit, icon_button, new_page_button, new_tab_button, row_shape,
    selectable, tab_area, tab_close_button, tab_list, tab_row,
};
use crate::theme::{self, Palette};

mod pinned;
mod unpinned;

/// The widest a rail tab of a single page or of Settings is drawn.
const TAB_MOST: f32 = 220.;
/// The least a rail tab narrows to, with more tabs than the rail has room for: half the widest.
/// Past that, they scroll along the rail.
pub(crate) const TAB_LEAST: f32 = TAB_MOST / 2.;
/// The room between two tabs of a list on the rail, and between the checkout's last and its +.
const GAP: f32 = 4.;

/// The least `count` tabs of a list on the rail take, each as narrow as it goes, with the room
/// between.
fn least(count: usize) -> f32 {
    let count = count as f32;
    count * TAB_LEAST + (count - 1.).max(0.) * GAP
}

/// The top rail's pages and tabs: the pinned pages in their pill, or the zone that says where one
/// goes, which stays put, then the rest in a strip (`strip`). Right-clicked where nothing has a
/// menu of its own, they open the tab area's (`layout_menus::tab_area`).
pub fn pages_and_tabs(shell: &Shell, cx: &mut Context<Shell>) -> Div {
    let p = theme::palette(cx);
    let pinned = (shell.win == Win::Main)
        .then(|| pinned::region(shell, shell.pinned_taking(cx), p, cx))
        .flatten();
    let keeps = shell.tab_hand.clone();
    let rail = div().min_w_0().h_full().flex().items_center().gap_1();
    let rail = gpui_kit::base::ElementExt::on_prepaint(rail, move |bounds, _, _| {
        keeps.keeps_at(Keep::TopRail, bounds);
    });
    tab_area(rail)
        .children(pinned)
        .child(strip(shell, p, cx))
}

/// The pages that are no checkout's (`pages`) and then the selected checkout's tabs (`tabs`), in
/// a strip that narrows to fit between the pinned pages' pill and the empty glass after it: the
/// tabs narrow with it to `TAB_LEAST`, and with more than that leaves room for, a wheel or a swipe
/// scrolls them along it. What's in it is in it directly, each narrowing no further than it can
/// show, so none runs over the next.
fn strip(shell: &Shell, p: Palette, cx: &mut Context<Shell>) -> Stateful<Div> {
    let strip = (div().id("rail-strip"))
        .debug_selector(|| "rail-strip".to_owned())
        .h_full()
        .flex()
        .items_center()
        .gap_1()
        .overflow_x_scroll();
    let tabs = tabs(shell, p, cx);
    let pages_listed = !shell.shared.read(cx).workspace.loose(shell.win).is_empty();
    let strip = if shell.win == Win::Main || pages_listed {
        pages(strip, shell, p, cx)
    } else {
        strip
    };
    let strip = strip.child(tabs);
    #[cfg(feature = "visual-check")]
    let strip = {
        use gpui_kit::base::ElementExt as _;
        strip.on_prepaint(crate::visual::noting("rail-strip".to_owned()))
    };
    strip
}

/// What the top rail shows after the pinned pages and before the selected checkout's tabs: the
/// loose pages the window lists, or the spot that takes the first while a page's tab is in hand,
/// and, in the main window, the Settings tab, while it's open, as tabs; their +, always there,
/// which opens the launcher for a loose page only (`docs/layout.md`); and, while a checkout is
/// selected, a hairline between them and its tabs, each put in `strip`. The loose pages move with
/// the sidebar's space on a switch while each space lists its own; shared by every space, they stay
/// put, as the pinned pages do.
fn pages(strip: Stateful<Div>, shell: &Shell, p: Palette, cx: &Context<Shell>) -> Stateful<Div> {
    let loose = unpinned::tabs(shell, p, cx);
    let settings = (shell.win == Win::Main)
        .then(|| unpinned::settings_tab(shell, p, cx))
        .flatten();
    let new_page = (new_page_button("rail-new-page", cx).small())
        .debug_selector(|| "rail-new-page".to_owned());
    let hairline = shell.shared.read(cx).workspace.branch(shell.win).map(|_| {
        (div().w(px(1.)).h(px(18.)).mx_1().flex_shrink_0())
            .debug_selector(|| "rail-separator".to_owned())
            .bg(p.muted.opacity(0.35))
    });
    strip
        .children(loose)
        .children(settings)
        .child(new_page)
        .children(hairline)
}

/// The selected checkout's tabs, in the top rail after the pages that are no checkout's, and the
/// new-tab button after them: each picked, kept, closed and dragged along the list as the person
/// likes, lit while it's the tab shown, rather than a pinned or a loose page. The button opens a
/// tab of the checkout, whichever page shows; small, it's `ROW_BUTTON` across, which the place
/// they're in keeps room for as they narrow. They move with the sidebar's space on a switch, as
/// the space's branch is theirs.
fn tabs(shell: &Shell, p: Palette, cx: &mut Context<Shell>) -> impl IntoElement + use<> {
    let by = shell.win;
    let listed: Rc<[usize]> = {
        let workspace = &shell.shared.read(cx).workspace;
        let at = workspace.selected_checkout(by);
        let count = workspace.branch(by).map_or(0, |unit| unit.tabs().len());
        (0..count)
            .filter(|tab| at.is_some_and(|(p, b)| workspace.shows(by, Spot::Checkout(p, b, *tab))))
            .collect()
    };
    let says: Vec<(u64, Work, Option<Hsla>)> = {
        let shared = shell.shared.read(cx);
        let tabs = shared.workspace.branch(by).map(BranchUnit::tabs);
        (listed.iter())
            .filter_map(|&tab| tabs?.get(tab))
            .map(|tab| says(shared, tab, p, cx))
            .collect()
    };
    let signs: Vec<Option<Div>> = (says.into_iter())
        .map(|(key, work, dot)| {
            Sign::new(|| format!("tab-{key}"), work, dot, cx).map(Sign::in_line)
        })
        .collect();
    let workspace = &shell.shared.read(cx).workspace;
    let project_index = workspace.active_project(shell.win).unwrap_or_default();
    let branch_index = workspace
        .project(shell.win)
        .map_or(0, |project| project.active_branch(shell.win));
    let branch = workspace.branch(shell.win);
    let tabs = branch.map(BranchUnit::tabs).unwrap_or_default();
    let link = branch.and_then(|unit| Hosts::global(cx).on_row(&unit.host).link);
    let shown = workspace.front(shell.win).and_then(Front::checkout);
    let rows = (listed.iter().zip(signs))
        .map(|(&tab_index, sign)| {
            let (at, tab) = ((project_index, branch_index, tab_index), &tabs[tab_index]);
            let active = shown == Some(at);
            let torn = shell.tab_hand.torn() == Some(tab.first().id);
            let holder = branch
                .and_then(|unit| unit.held(tab_index))
                .unwrap_or_default();
            if holder != by || torn {
                let restores = workspace.comes_back_to(by, holder);
                return away((at, tab), (active, restores), p, cx);
            }
            let row = Shell::tab_press(rail_tab(("rail-tab", tab_index), active, p), at, cx);
            let row = crate::terminals::with_tab_menu(row, tab);
            #[cfg(feature = "visual-check")]
            let row = {
                use gpui_kit::base::ElementExt as _;
                row.on_prepaint(crate::visual::noting(format!("rail-tab-{tab_index}")))
            };
            let list = (Axis::Horizontal, &shell.tab_hand);
            let tab_at = (at, tab, link.as_ref());
            tab_row(row, tab_at, list, p, cx, |row, faces, cx| {
                match (tab, faces.first()) {
                    (Tab::Single(_), Some(face)) => {
                        let close = ("rail-tab-close", tab_index);
                        let close = tab_close_button(close, at, CLOSE, p, cx)
                            .debug_selector(move || format!("rail-tab-close-{tab_index}"));
                        let label = (face.icon(13.), face.label("rail-tab", p));
                        single_page(row, label, sign, close)
                    }
                    _ => row
                        .px(px(3.))
                        .child(split_chips(faces, p, cx))
                        .children(sign),
                }
            })
        })
        .collect::<Vec<_>>();
    let narrowest = branch.map(|_| least(rows.len()) + GAP + ROW_BUTTON);
    let list = ((project_index, branch_index), Axis::Horizontal);
    let tabs = (shell.carry(div(), cx))
        .min_w_0()
        .h_full()
        .flex()
        .items_center()
        .gap(px(GAP))
        .child(tab_list(&shell.tab_hand, list, (rows, listed), px(GAP), p, cx))
        .when(branch.is_some(), |tabs| {
            let select = cx.listener(move |this, _, _, cx| {
                let by = this.win;
                this.shared.update(cx, |shared, cx| {
                    shared
                        .workspace
                        .select_branch(by, project_index, branch_index);
                    cx.notify();
                });
                cx.notify();
            });
            tabs.child(
                new_tab_button("rail-new-tab", cx)
                    .small()
                    .debug_selector(|| "new-tab-button".to_owned())
                    .on_mouse_down(MouseButton::Left, select),
            )
        });
    sliding(tabs, narrowest)
}

/// What a tab's sign says, which its row shows after a single pane's icon, or after all of a
/// split's panes: the tab's key, its chats' work for its spinner (`docs/activity.md`), and its
/// dot, what's most urgent: a terminal that waits for the person, then what a chat has for them,
/// then whatever a terminal's doing.
fn says(shared: &Shared, tab: &Tab, p: Palette, cx: &App) -> (u64, Work, Option<Hsla>) {
    let chats = shared.tab_chats_activity(tab, cx);
    let chat = (chats.attention).map(|attention| attention_colour(attention, p));
    let dot = match shared.tab_terminal_colour(tab, p) {
        Some((colour, true)) => Some(colour),
        Some((colour, false)) => chat.or(Some(colour)),
        None => chat,
    };
    (tab.first().id, chats.work, dot)
}

/// The colour of a rail tab's dot for what its chats have for the person, which says which it is.
fn attention_colour(attention: Attention, p: Palette) -> Hsla {
    match attention {
        Attention::NeedsYou => p.text,
        Attention::Failed => p.danger,
        Attention::Unread => p.muted,
    }
}

/// The widest a chip of a split gets in the strip.
const CHIP_MAX: f32 = 180.;

/// A split tab's panes, by their `faces`: chips, each as wide as its title, to a point, each with
/// its close button.
fn split_chips(faces: &[Face], p: Palette, cx: &Context<Shell>) -> Div {
    let chips = faces.iter().map(|face| {
        let close = pane_close_button("pane-chip-close", face.id, CLOSE, p, cx);
        face.chip("pane-chip", p)
            .max_w(px(CHIP_MAX))
            .pl_1p5()
            .pr_0p5()
            .bg(p.hover)
            .child(close)
    });
    div()
        .flex_1()
        .min_w_0()
        .flex()
        .items_center()
        .gap_1()
        .children(chips)
}

/// `piece`, the space's own on the top rail, carried with the sidebar's space on a switch
/// (`Shell::carry`) inside its own place on the rail, as tall as the rail: the place stays put and
/// clips it, so sliding out and in it never runs over what stays beside it,
/// the pinned pages, the pages' + and the window's buttons (`docs/layout.md`, Motion). A place
/// that clips would narrow to nothing, so it narrows to `least` when it's given, as far as the
/// tabs in it narrow, and not at all otherwise.
pub(super) fn sliding(piece: impl IntoElement, least: Option<f32>) -> Div {
    let place = match least {
        Some(least) => div().min_w(px(least)),
        None => div().flex_shrink_0(),
    };
    (place.h_full())
        .flex()
        .items_center()
        .overflow_hidden()
        .child(piece)
}

/// A tab in the top rail, a checkout's, a loose page's or Settings', shaped as `rail_shape` has
/// it, its text muted unless it's `active`.
fn rail_tab(id: impl Into<ElementId>, active: bool, p: Palette) -> Stateful<Div> {
    selectable(rail_shape(id), active, (p.selected, p.hover))
        .when(!active, |tab| tab.text_color(p.muted))
}

/// The tab `tab` at `at` that another window holds, in the top rail of a window it was torn off
/// (`shell/torn.rs`): dimmed, with, where it `restores` here, the button that brings it back.
/// Picked, the window shows that it's open in another window in its place, or, a window torn
/// off, brings that one in front; it isn't dragged.
fn away(
    (at, tab): ((usize, usize, usize), &Tab),
    (active, restores): (bool, bool),
    p: Palette,
    cx: &Context<Shell>,
) -> (u64, AnyElement) {
    let first = tab.first().id;
    let back = move |this: &mut Shell, window: &mut Window, cx: &mut Context<Shell>| {
        this.restore_tab(at, window, cx);
    };
    let restore = restores.then_some((("rail-tab-restore", first), back));
    let row = Shell::tab_press(rail_tab(("rail-tab", at.2), active, p), at, cx);
    (
        first,
        away_tab(row, &Face::all(tab, None, crate::providers::dark(cx)), restore, cx)
            .into_any_element(),
    )
}

/// `tab`, on the top rail, of what another window holds: its `faces` dimmed and, with `restore`,
/// the button known by its id at its end that brings it back as it says.
pub(super) fn away_tab(
    tab: Stateful<Div>,
    faces: &[Face],
    restore: Option<(
        impl Into<ElementId>,
        impl Fn(&mut Shell, &mut Window, &mut Context<Shell>) + 'static,
    )>,
    cx: &Context<Shell>,
) -> Stateful<Div> {
    let titles: Vec<&str> = faces.iter().map(|face| face.title.as_ref()).collect();
    let icon = faces.first().map(|face| face.icon(13.));
    let restore = restore.map(|(id, back)| {
        icon_button(id, IconName::Undo2, "Restore to This Window", cx)
            .xsmall()
            .on_click(cx.listener(move |this, _, window, cx| {
                cx.stop_propagation();
                back(this, window, cx);
            }))
    });
    let dimmed = div()
        .min_w_0()
        .flex()
        .items_center()
        .gap(px(6.))
        .opacity(AWAY)
        .children(icon)
        .child(cut_to_fit(titles.join("  ·  ")));
    tab.max_w(px(TAB_MOST))
        .pl_2()
        .pr_1()
        .child(dimmed)
        .children(restore)
}

/// How much a tab another window holds shows of itself.
const AWAY: f32 = 0.45;

/// A tab's shape in the top rail, without what the pointer does to it: a row 28 high that
/// narrows to `TAB_LEAST` to fit beside the others.
fn rail_shape(id: impl Into<ElementId>) -> Stateful<Div> {
    (row_shape(id).h(px(28.)))
        .flex_shrink(1.)
        .min_w(px(TAB_LEAST))
        .overflow_hidden()
}

/// What a rail tab of a single page or of Settings shows, at most `TAB_MOST` wide: its `icon`,
/// `sign` when there's one, its `title` and `close`.
fn single_page(
    tab: Stateful<Div>,
    (icon, title): (AnyElement, Div),
    sign: Option<Div>,
    close: Stateful<Div>,
) -> Stateful<Div> {
    tab.max_w(px(TAB_MOST))
        .pl_2()
        .pr_1()
        .child(icon)
        .children(sign)
        .child(title)
        .child(close)
}

#[cfg(test)]
mod tests;
