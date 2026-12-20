//! The shown tab's panes: a split's two sides with a divider between them, dragged to share
//! the room otherwise; over each pane its header (`pane_header`); and, while a tab or pane is in
//! hand, the sides of each pane it can be dropped on, the one under the pointer lit as far as it
//! would reach.

use std::rc::Rc;

use gpui_kit::base::ElementExt as _;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, Context, Div, DragMoveEvent, InteractiveElement as _, IntoElement,
    ParentElement as _, Pixels, Point, Render, SharedString, Styled, Window, deferred, div, point,
    px, relative,
};

use super::entering::{Over, hears_the_pointer};
use super::reorder::TabHand;
use super::tab_face::Face;
use super::{Shared, Shell};
use crate::model::{Edge, Pane, SPLIT_MIN, Split, SplitAxis, Tab, Win};
use crate::settings;
use crate::theme::card::{away, island};
use crate::theme::{self, Palette};

/// What's in hand, to split a pane with or to put in the strip.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dragged {
    /// A tab, as `(project, branch, tab)`.
    Tab(usize, usize, usize),
    /// A pane of a split.
    Pane(u64),
    /// A loose page the window lists (`docs/sidebar.md` 11), known by its pane, which is its
    /// only face.
    Loose,
}

/// Where the chip sits from the pointer: just up and left of it, the pointer over its icon.
const CHIP_AT: Point<Pixels> = point(px(12.), px(14.));

/// A tab or pane in hand. A pane of a split, or a loose page or a tab off its list, is drawn under
/// the pointer as its panes' icons and titles; a tab on its list is drawn by its list, and one
/// held where letting go would tear it off as a card over the app's windows (`flight/card.rs`),
/// which can leave the window.
#[derive(Clone)]
pub struct DraggedPane {
    pub what: Dragged,
    pub faces: Vec<Face>,
    /// For a tab, what says whether it's off its list.
    pub hand: Option<Rc<TabHand>>,
    /// Where in what was taken up the pointer took hold, so the chip is drawn by the pointer
    /// rather than as far into it.
    pub grab: Point<Pixels>,
}

impl DraggedPane {
    /// The chip under the pointer, for what was taken up `grab` in from its corner.
    pub fn chip(&self, grab: Point<Pixels>) -> Self {
        DraggedPane {
            grab,
            ..self.clone()
        }
    }
}

impl Render for DraggedPane {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let elsewhere = |hand: &Rc<TabHand>| !hand.chip_shows() || hand.torn().is_some();
        if self.hand.as_ref().is_some_and(elsewhere) {
            return div();
        }
        let pill = chip_pill(&self.faces, theme::palette(cx));
        let pill = match self.hand.clone() {
            Some(hand) => pill.on_prepaint(move |drawn, window, _| {
                hand.chip_drawn(drawn - window.mouse_position());
            }),
            None => pill,
        };
        under_pointer(pill, self.grab)
    }
}

/// The chip under the pointer for what's in hand, by its panes' `faces`, taken up `grab` in
/// from its corner: a tab off its list, a pane of a split, or a pinned page off its grid.
pub fn drag_chip(faces: &[Face], grab: Point<Pixels>, p: Palette) -> Div {
    under_pointer(chip_pill(faces, p), grab)
}

/// `chip` placed under the pointer for what was taken up `grab` in from its corner.
fn under_pointer(chip: Div, grab: Point<Pixels>) -> Div {
    let by = (grab - CHIP_AT).max(&Point::default());
    div().pl(by.x).pt(by.y).child(chip)
}

/// The chip itself for what's in hand, by its panes' `faces`.
fn chip_pill(faces: &[Face], p: Palette) -> Div {
    let split = faces.len() > 1;
    let faces = faces
        .iter()
        .map(|face| face.chip("drag-chip", p).max_w(px(200.)).px_1p5())
        .map(|chip| chip.when(split, |chip| chip.bg(p.hover)));
    div()
        .h(px(28.))
        .px_1()
        .flex()
        .items_center()
        .gap_1()
        .rounded(px(6.))
        .border_1()
        .border_color(p.hairline)
        .bg(p.raised)
        .shadow_md()
        .text_sm()
        .text_color(p.text)
        .children(faces)
}

/// A split's divider in hand, by the split's path in its tab.
#[derive(Clone)]
pub struct SplitDivider(Vec<bool>);

impl Shell {
    /// The shown tab: its pane, or its split.
    pub(super) fn tab_content(&self, tab: &Tab, cx: &Context<Self>) -> AnyElement {
        let p = theme::palette(cx);
        let in_hand = cx.has_active_drag() && !self.shared.read(cx).workspace.apart_shown(self.win);
        self.part(tab, Vec::new(), p, in_hand, cx)
    }

    fn part(
        &self,
        tab: &Tab,
        path: Vec<bool>,
        p: Palette,
        in_hand: bool,
        cx: &Context<Self>,
    ) -> AnyElement {
        match tab {
            Tab::Single(pane) => {
                let in_split = !path.is_empty();
                self.pane_part(pane, in_split, p, in_hand, cx)
            }
            Tab::Split(split) => self.split_part(split, path, p, in_hand, cx),
        }
    }

    fn split_part(
        &self,
        split: &Split,
        path: Vec<bool>,
        p: Palette,
        in_hand: bool,
        cx: &Context<Self>,
    ) -> AnyElement {
        let row = split.axis == SplitAxis::Row;
        let ratio = split.ratio.clamp(SPLIT_MIN, 1. - SPLIT_MIN);
        let side = |path: &[bool], second: bool| {
            let mut path = path.to_vec();
            path.push(second);
            path
        };
        let first = self.part(&split.first, side(&path, false), p, in_hand, cx);
        let second = self.part(&split.second, side(&path, true), p, in_hand, cx);
        let id = SharedString::from(format!("split-{path:?}"));
        let dragged = path.clone();
        div()
            .size_full()
            .min_w_0()
            .min_h_0()
            .flex()
            .when(!row, Styled::flex_col)
            .on_drag_move(
                cx.listener(move |this, event: &DragMoveEvent<SplitDivider>, _, cx| {
                    if event.drag(cx).0 != dragged {
                        return;
                    }
                    let (bounds, at) = (event.bounds, event.event.position);
                    let share = if row {
                        (at.x - bounds.left()) / bounds.size.width
                    } else {
                        (at.y - bounds.top()) / bounds.size.height
                    };
                    this.shared.update(cx, |shared, cx| {
                        shared.resize_split(this.win, &dragged, share, cx);
                    });
                }),
            )
            .child(
                div()
                    .min_w_0()
                    .min_h_0()
                    .flex()
                    .map(|side| {
                        if row {
                            side.h_full().w(relative(ratio))
                        } else {
                            side.w_full().h(relative(ratio))
                        }
                    })
                    .child(first),
            )
            .child(theme::card::seam(id, row, SplitDivider(path)))
            .child(div().flex_1().min_w_0().min_h_0().flex().child(second))
            .into_any_element()
    }

    fn pane_part(
        &self,
        pane: &Pane,
        in_split: bool,
        p: Palette,
        in_hand: bool,
        cx: &Context<Self>,
    ) -> AnyElement {
        let id = pane.id;
        let alone_apart = self.shared.read(cx).workspace.apart_shown(self.win) && !in_split;
        let here = !alone_apart && self.is_in(Over::Pane(id), cx);
        let dimmed = !alone_apart && !here && settings::get(cx).fade_inactive_tabs;
        island(p)
            .debug_selector(move || format!("pane-{id}"))
            .when(here, |island| island.border_color(p.focus_line))
            .size_full()
            .flex()
            .flex_col()
            .children(crate::chat_backdrop::behind(pane, cx))
            .child(hears_the_pointer(Over::Pane(id), cx))
            .map(|part| {
                if alone_apart {
                    part.children(self.page_bar(pane, p, cx))
                } else {
                    part.child(self.pane_header(pane, in_split, p, cx))
                }
            })
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .min_w_0()
                    .child(self.pane_content(pane, p, cx)),
            )
            .when(dimmed, |part| part.child(away(p.away_by(settings::get(cx).fade_strength()))))
            .when(in_hand, |part| {
                part.children(drop_zones(pane.id, p, cx).into_iter().map(deferred))
                    .child(deferred(self.tear_zone(p, cx)))
            })
            .into_any_element()
    }
}

impl Shared {
    /// The split at `path` in the shown tab gives its first side `share` of the room.
    fn resize_split(&mut self, by: Win, path: &[bool], share: f32, cx: &mut Context<Self>) {
        let shown = self.workspace.tab_shown_mut(by);
        let Some(split) = shown.and_then(|tab| tab.split_at_mut(path)) else {
            return;
        };
        let share = share.clamp(SPLIT_MIN, 1. - SPLIT_MIN);
        if (split.ratio - share).abs() > f32::EPSILON {
            split.ratio = share;
            cx.notify();
        }
    }

    /// `held` dropped on `edge` of pane `target`.
    fn drop_on_pane(
        &mut self,
        by: Win,
        held: Dragged,
        target: u64,
        edge: Edge,
        cx: &mut Context<Self>,
    ) {
        let selected = self.workspace.selected_checkout(by);
        let Some(unit) = self.workspace.branch_mut(by) else {
            return;
        };
        let moved = match held {
            Dragged::Tab(project, branch, at) if Some((project, branch)) == selected => {
                unit.drop_tab(by, at, target, edge)
            }
            Dragged::Tab(..) | Dragged::Loose => false,
            Dragged::Pane(id) => unit.move_pane(by, id, target, edge),
        };
        if moved {
            cx.notify();
        }
    }

    /// `held` dropped on the tab at `at` in the strip: a pane of a split goes where that tab
    /// is, and so does a tab from another checkout's list. A tab of this list is the list's to
    /// place, as it's let go.
    pub(super) fn drop_on_strip(
        &mut self,
        by: Win,
        held: &DraggedPane,
        at: (usize, usize, usize),
        cx: &mut Context<Self>,
    ) {
        let (project, branch, to) = at;
        match held.what {
            Dragged::Pane(id) => {
                if let Some(unit) = self.workspace.unit_mut(project, branch)
                    && unit.pane_to_tab(by, id, to)
                {
                    cx.notify();
                }
            }
            Dragged::Tab(..) | Dragged::Loose => {
                self.drop_tab_on_checkout(by, held, (project, branch), to, cx);
            }
        }
    }

    /// A tab from another checkout's list in the sidebar, let go over the checkout `to`,
    /// as `(project, branch)`: it moves there, at `at` among its tabs, and shows
    /// (`docs/sidebar.md` 5). It's found by its pane, as its place may have changed since it
    /// was taken up; one from the checkout itself is its list's to place.
    pub(crate) fn drop_tab_on_checkout(
        &mut self,
        by: Win,
        held: &DraggedPane,
        to: (usize, usize),
        at: usize,
        cx: &mut Context<Self>,
    ) {
        let Some(face) = held.faces.first() else {
            return;
        };
        match held.what {
            Dragged::Tab(..) => {}
            Dragged::Loose => return self.settle_loose((by, face.id), to, at, cx),
            Dragged::Pane(_) => return,
        }
        let Some((from, _)) = self.workspace.find_pane(|pane| pane.id == face.id) else {
            return;
        };
        if self.workspace.move_tab_to_checkout(by, from, to, at) {
            cx.notify();
        }
    }
}

/// Over a pane while something's in hand: a strip along each side to drop it on, and under
/// them how far it would reach, lit while it's over that side. Its middle is no side's: a tab
/// let go there in the main window opens in a window of its own (`torn.rs`).
fn drop_zones(target: u64, p: Palette, cx: &Context<Shell>) -> Vec<AnyElement> {
    let lit = p.accent.opacity(0.16);
    let line = p.accent.opacity(0.6);
    let zones = Edge::ALL.into_iter().map(|edge| {
        let group = SharedString::from(format!("drop-{target}-{edge:?}"));
        let zone = div().absolute().map(|zone| match edge {
            Edge::Left => zone.left_0().top_0().bottom_0().w(relative(0.25)),
            Edge::Right => zone.right_0().top_0().bottom_0().w(relative(0.25)),
            Edge::Top => zone
                .left(relative(0.25))
                .right(relative(0.25))
                .top_0()
                .h(relative(0.25)),
            Edge::Bottom => zone
                .left(relative(0.25))
                .right(relative(0.25))
                .bottom_0()
                .h(relative(0.25)),
        });
        let reach = div()
            .absolute()
            .map(|reach| match edge {
                Edge::Left => reach.left_0().top_0().h_full().w(relative(2.)),
                Edge::Right => reach.right_0().top_0().h_full().w(relative(2.)),
                Edge::Top => reach
                    .left(relative(-0.5))
                    .top_0()
                    .w(relative(2.))
                    .h(relative(2.)),
                Edge::Bottom => (reach.left(relative(-0.5)))
                    .bottom_0()
                    .w(relative(2.))
                    .h(relative(2.)),
            })
            .rounded(px(6.))
            .group_drag_over::<DraggedPane>(group.clone(), move |style| {
                style.bg(lit).border_2().border_color(line)
            })
            .drag_over::<DraggedPane>(|style, _, _, _| style);
        zone.id(group.clone())
            .debug_selector({
                let group = group.clone();
                move || group.to_string()
            })
            .group(group)
            .child(reach)
            .on_drop(cx.listener(move |this, held: &DraggedPane, _, cx| {
                this.shared.update(cx, |shared, cx| {
                    shared.drop_on_pane(this.win, held.what, target, edge, cx);
                });
            }))
            .into_any_element()
    });
    zones.collect()
}

#[cfg(test)]
mod tests;
