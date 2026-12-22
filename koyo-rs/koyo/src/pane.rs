//! Tab contents: each pane's chat, terminal, page, the checkout's Editor, a viewer, the agent
//! desktop or a device, and placeholders for what a pane shows until its view is made.

use gpui_kit::{
    AnyElement, Context, Div, ElementId, Entity, Hsla, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, Stateful, Styled as _, div, px,
};

use crate::model::{Content, Pane, ViewerFile};
use crate::shell::Shell;
use crate::symbol::{Weight, symbol};
use crate::theme::Palette;

/// How big a tab's close button draws its ×, Apple's `xmark` at this many points.
pub const CLOSE: f32 = 8.;
/// A button in a row down the sidebar, a branch's row's `…` or `+` or a tab's ×: Arc's size,
/// bigger than a tab bar's.
pub const ROW_BUTTON: f32 = 24.;
/// How big a sidebar row's close button draws its ×, in points of Apple's `xmark`.
pub const ROW_GLYPH: f32 = 12.;

/// A tab's close button: an X, lit when the pointer's over it.
pub fn close_button(id: impl Into<ElementId>, p: Palette) -> Stateful<Div> {
    sized_close_button(id, CLOSE, p)
}

/// A close button whose ×, Apple's `xmark`, is drawn at `glyph` points, for a row taller than a
/// tab.
pub fn sized_close_button(id: impl Into<ElementId>, glyph: f32, p: Palette) -> Stateful<Div> {
    tab_button(id, p).child(symbol("xmark", glyph).weight(Weight::Medium))
}

/// A round mark of `color`, as a tab or a row says how something's doing.
pub fn dot(color: Hsla) -> Div {
    div().size(px(7.)).flex_shrink_0().rounded_full().bg(color)
}

/// `button`, a tab's, at a sidebar row's size.
pub fn row_sized(button: Stateful<Div>) -> Stateful<Div> {
    button.size(px(ROW_BUTTON)).rounded(px(6.))
}

/// A small square button in a tab, lit when hovered, without what's drawn in it.
pub fn tab_button(id: impl Into<ElementId>, p: Palette) -> Stateful<Div> {
    crate::button::bare(id)
        .size(px(18.))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(4.))
        .hover(|style| style.bg(p.hover))
}

impl Shell {
    /// What `pane` shows: its chat's, its terminal's, its page's, the Editor's, a viewer's, the
    /// agent desktop's or a device's view, once made (`Shell::make_shown`); until then, what
    /// stands in for it.
    pub fn pane_content(&self, pane: &Pane, p: Palette, cx: &Context<Self>) -> AnyElement {
        match &pane.content {
            Content::Chat(_) => (self.shared.read(cx).chat_tabs.view(pane.id)).map_or_else(
                || div().size_full().into_any_element(),
                |chat| chat.clone().into_any_element(),
            ),
            Content::Terminal(held) => {
                (self.terminal_pane(held, p, cx)).unwrap_or_else(|| terminal(p))
            }
            Content::TerminalGroup(group) => {
                let shown = (self.terminal_pane(&group.shown().terminal, p, cx))
                    .unwrap_or_else(|| terminal(p));
                self.terminal_group_pane(pane.id, group, shown, p, cx)
            }
            Content::CliChat(chat) => (chat.terminal.as_ref())
                .and_then(|held| self.shared.read(cx).cli_chat_content(held))
                .unwrap_or_else(|| terminal(p)),
            Content::Browser(browser) => view_or_empty(browser.view()),
            Content::Editor(view) => view_or_empty(view.as_ref()),
            Content::Viewer(ViewerFile::Open(viewer)) => viewer.clone().into_any_element(),
            Content::Viewer(ViewerFile::Unopened(_)) => gpui_kit::Empty.into_any_element(),
            Content::Desktop(view) => view_or_empty(view.as_ref()),
            Content::Device(device) => view_or_empty(device.view()),
            Content::Launcher => self.shared.read(cx).launcher_content(pane.id),
        }
    }
}

/// `view`, or nothing while there's none.
fn view_or_empty<V: Render>(view: Option<&Entity<V>>) -> AnyElement {
    view.cloned().map_or_else(
        || gpui_kit::Empty.into_any_element(),
        IntoElement::into_any_element,
    )
}

fn terminal(p: Palette) -> AnyElement {
    div()
        .size_full()
        .p_4()
        .bg(p.sunken)
        .font_family(p.mono)
        .text_sm()
        .text_color(p.text)
        .flex()
        .flex_col()
        .gap_1()
        .child("$ cargo test -p ledger")
        .child(div().text_color(p.muted).child("running 42 tests"))
        .child(
            div()
                .text_color(p.muted)
                .child("test result: ok. 42 passed"),
        )
        .child("$ ")
        .into_any_element()
}
