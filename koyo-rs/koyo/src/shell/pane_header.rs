//! The header over each pane of a checkout's tab (`docs/layout.md`, Headers), alone in its tab or
//! in a split: the pane's icon and title, and quietly after it how the checkout's host's link
//! stands while it isn't online (`docs/hosts.md` 6.1), then what its content adds (a chat's card
//! controls, a terminal's standing, a page's toolbar, the diffs' layout, a device's buttons; a
//! file's place in its title's stead), then its buttons: split right and split down, on a chat's
//! or a terminal's the right panel's Changes and Files, in a split the one that takes the pane
//! into a tab of its own, and close. A split's, dragged, moves the pane. A pinned or a loose page
//! alone in its tab has none: only its toolbar, while the address bar is in the page.

use gpui_kit::assets::IconName;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Action, AnyElement, AnyView, App, AppContext as _, Context, Div, InteractiveElement as _,
    IntoElement, ParentElement as _, Point, Stateful, StatefulInteractiveElement as _, Styled as _,
    div, px,
};

use super::elements::closes_pane;
use super::splits::{Dragged, DraggedPane};
use super::splitting::{SplitDown, SplitRight};
use super::tab_face::Face;
use super::{CloseTab, Shell};
use crate::hosts::Hosts;
use crate::model::{Content, Edge, Editor, EditorFile, Pane};
use crate::pane::unsaved_dot;
use crate::settings;
use crate::theme::{Palette, header};

/// How wide a title may grow beside what the pane's content shows in the header.
const TITLE_ROOM: f32 = 220.;

/// Where what a pane's content shows in its header goes: the room between the title and the
/// buttons, what's in it centred top to bottom.
fn part() -> Div {
    div().h_full().flex_1().min_w_0().flex().items_center()
}

/// What a pane's content shows in its header: beside its title, or in its place.
enum Bar {
    Beside(AnyElement),
    Instead(AnyElement),
}

impl Shell {
    /// The header over `pane`, which is one of a split when `in_split`.
    pub(super) fn pane_header(
        &self,
        pane: &Pane,
        in_split: bool,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let checkout = self.workspace.branch().filter(|_| self.workspace.checkout_shown());
        let link = checkout.and_then(|unit| Hosts::global(cx).on_row(&unit.host).link);
        let (id, face) = (pane.id, Face::of(pane, link.as_ref(), cx));
        let moves = in_split && !self.workspace.apart_shown();
        let current = self.is_current(id);
        let title = header::title(face.icon(header::TITLE_ICON), face.label("pane-header", p), p);
        let dirty = face.dirty;
        let panels = matches!(
            pane.content,
            Content::Chat(_) | Content::CliChat(_) | Content::Terminal(_)
        );
        let splits = self.workspace.checkout_shown().then(|| self.split_buttons(id, p, cx));
        header::bar(p)
            .id(("pane-header", id))
            .debug_selector(move || format!("pane-header-{id}"))
            .when(moves, move |header| {
                let held = DraggedPane {
                    what: Dragged::Pane(id),
                    faces: vec![face],
                    hand: None,
                    grab: Point::default(),
                };
                header.cursor_grab().on_drag(held, |held, grab, _, cx| {
                    let chip = held.chip(grab);
                    cx.new(|_| chip)
                })
            })
            .map(|header| match self.content_bar(pane, p, cx) {
                Some(Bar::Beside(bar)) => header
                    .child(title.flex_initial().max_w(px(TITLE_ROOM)))
                    .child(part().child(bar)),
                Some(Bar::Instead(bar)) => header.child(part().child(bar)),
                None => header.child(title),
            })
            .children(splits.into_iter().flatten())
            .when(panels, |header| header.children(self.panel_buttons(cx)))
            .when(moves, |header| header.child(self.own_tab_button(id, p, cx)))
            .child(self.close_button(id, (dirty, current), p, cx))
    }

    /// What `pane`'s content shows in its header: a chat's card controls, a terminal's
    /// standing and buttons, a page's toolbar, the diffs' counts and layout, a device's
    /// standing and buttons; or, in place of the title, where a file is.
    fn content_bar(&self, pane: &Pane, p: Palette, cx: &mut Context<Self>) -> Option<Bar> {
        let beside = |view: AnyView| Bar::Beside(view.into_any_element());
        match &pane.content {
            Content::Chat(_) => self.chat_tabs.header(pane.id).map(beside),
            Content::Terminal(Some(id)) => {
                let bar = self.terminal_bar(*id, p, cx)?;
                Some(Bar::Beside(bar.into_any_element()))
            }
            Content::Browser(browser) => browser.header().map(beside),
            Content::Editor(Editor::Changes(Some(diffs))) => Some(beside(diffs.header())),
            Content::Editor(Editor::File(EditorFile::Open(file))) => {
                Some(Bar::Instead(file.read(cx).header().into_any_element()))
            }
            Content::Device(_) => pane.bar(cx).map(beside),
            Content::Editor(_)
            | Content::Terminal(None)
            | Content::CliChat(_)
            | Content::Desktop(_)
            | Content::Launcher => None,
        }
    }

    /// The buttons that split pane `id` with a new pane right of it and under it.
    fn split_buttons(&self, id: u64, p: Palette, cx: &mut Context<Self>) -> [Stateful<Div>; 2] {
        let right: (_, _, _, _, Box<dyn Action>) =
            (Edge::Right, "pane-split-right", IconName::Columns2, "Split Right", Box::new(SplitRight));
        let down: (_, _, _, _, Box<dyn Action>) =
            (Edge::Bottom, "pane-split-down", IconName::Rows2, "Split Down", Box::new(SplitDown));
        [right, down].map(|(edge, name, glyph, says, key)| {
            let button = header::button((name, id), glyph, false, p)
                .debug_selector(move || format!("{name}-{id}"))
                .on_click(cx.listener(move |this, _, window, cx| {
                    cx.stop_propagation();
                    this.split_with_new(id, edge, window, cx);
                }));
            header::tip(button, says, Some(key))
        })
    }

    /// The bar over a pinned or a loose page alone in its tab, which has no header: the page's
    /// toolbar alone, while the address bar is in the page.
    pub(super) fn page_bar(&self, pane: &Pane, p: Palette, cx: &App) -> Option<Div> {
        let Content::Browser(browser) = &pane.content else {
            return None;
        };
        let toolbar = browser.header().filter(|_| !settings::get(cx).address_in_sidebar())?;
        Some(header::bar(p).child(part().child(toolbar)))
    }

    /// Whether pane `id` is the one the person is in, of the tab shown.
    pub(crate) fn is_current(&self, id: u64) -> bool {
        (self.workspace.tab_shown()).is_some_and(|tab| tab.current().id == id)
    }

    /// The button that takes pane `id` out of its split into a tab of its own.
    fn own_tab_button(&self, id: u64, p: Palette, cx: &mut Context<Self>) -> Stateful<Div> {
        let button = header::button(("pane-own-tab", id), IconName::SquareArrowOutUpRight, false, p)
            .debug_selector(move || format!("pane-own-tab-{id}"))
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.pane_to_own_tab(id, cx);
            }));
        header::tip(button, "Open in a Tab of Its Own", None)
    }

    /// The button that closes pane `id`, out of its split or with its tab, asking first about
    /// unsaved edits; a dot in its × place while its file has them. On the pane the person is
    /// in, it's what Close Tab does.
    fn close_button(
        &self,
        id: u64,
        (dirty, current): (bool, bool),
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let button = if dirty {
            header::frame(("pane-close", id), false, p).child(unsaved_dot(p))
        } else {
            header::button(("pane-close", id), IconName::X, false, p)
        };
        let button = closes_pane(button, "pane-close", id, cx);
        let key = current.then(|| -> Box<dyn Action> { Box::new(CloseTab) });
        header::tip(button, "Close", key)
    }

    /// Takes pane `id` out of its split into a tab right after the one shown.
    fn pane_to_own_tab(&mut self, id: u64, cx: &mut Context<Self>) {
        if let Some(unit) = self.workspace.branch_mut() {
            let after = unit.shown().map_or(0, |shown| shown + 1);
            if unit.pane_to_tab(id, after) {
                cx.notify();
            }
        }
    }
}
