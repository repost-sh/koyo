//! The window's right sidebar (`docs/layout.md`): the details of a chat (`chat/view/details.rs`),
//! beside the panes of the tab shown, where that tab is a checkout's and holds a chat. It shows
//! the card of the chat the person is in, or was last in of that tab's, so going to the Editor
//! or a terminal beside a chat leaves its card where it was. ⌘⇧B and the chat's header open and
//! close it, for every chat alike, and the button in its own header closes it: a header as a
//! pane's is, what it is at its left. Its left edge, dragged, sizes it, kept in settings once
//! it's let go; double-clicked, it's as wide as it comes again. A press in it leaves the person
//! in the pane they were in.

use gpui_kit::assets::IconName;
use gpui_kit::{
    App, ClickEvent, Context, Div, DragMoveEvent, InteractiveElement as _, ParentElement as _,
    StatefulInteractiveElement as _, Styled as _, Window, div, px,
};

use super::{Shell, icon};
use crate::chat::ToggleDetails;
use crate::model::Content;
use crate::settings;
use crate::theme::{self, Palette, card, header, on_mac};

/// How wide the sidebar comes, as wide as the phone's page of the same for its size
/// (`chat/view/details.rs`), and what it's kept within as its edge is dragged.
const WIDTH: f32 = on_mac(402.);
const NARROWEST: f32 = 240.;
const WIDEST: f32 = 640.;
/// What the sidebar leaves the panes beside it, at its widest.
const PANES_ROOM: f32 = 480.;

/// The drag payload while the sidebar's left edge is being dragged.
#[derive(Clone)]
pub struct ChatDetailsResize;

/// The sidebar's header: what it is, and the button that closes it.
fn bar(p: Palette) -> Div {
    let title = header::title(icon(IconName::Info, header::TITLE_ICON), div().child("Details"), p);
    let close = header::button("chat-details-close", IconName::X, false, p)
        .debug_selector(|| "chat-details-close".to_owned())
        .on_click(|_, _, cx| {
            settings::update(cx, |settings| settings.chat_details.open = false);
        });
    header::bar(p)
        .debug_selector(|| "chat-details-bar".to_owned())
        .child(title)
        .child(header::tip(close, "Close", Some(Box::new(ToggleDetails))))
}

impl Shell {
    /// The chat pane whose card the sidebar shows: of the chats in the checkout's tab shown, the
    /// one the person is in or was in last, and the first until they've been in any.
    pub(crate) fn chat_detailed(&self, cx: &App) -> Option<u64> {
        let (workspace, by) = (&self.shared.read(cx).workspace, self.win);
        let tab = workspace
            .tab_shown(by)
            .filter(|_| workspace.checkout_shown(by))?;
        let chats =
            (tab.panes().into_iter().rev()).filter(|pane| matches!(pane.content, Content::Chat(_)));
        chats.max_by_key(|pane| pane.entered_at).map(|pane| pane.id)
    }

    /// The sidebar, right of the panes, while it's open and the tab shown has a chat.
    pub(super) fn chat_details(&self, window: &Window, cx: &mut Context<Self>) -> Option<Div> {
        let open = settings::get(cx).chat_details.open;
        let pane = self.chat_detailed(cx).filter(|_| open)?;
        let shown = self.shared.read(cx).chat_tabs.card(pane)?;
        let width = self.chat_details_width(window, cx);
        let seam = card::seam("chat-details-resize", true, ChatDetailsResize).on_click(
            |event: &ClickEvent, _, cx| {
                if event.click_count() >= 2 {
                    settings::update(cx, |settings| settings.chat_details.width = None);
                }
            },
        );
        let p = theme::palette(cx);
        let island = card::island(p)
            .debug_selector(|| "chat-details-sidebar".to_owned())
            .h_full()
            .w(px(width))
            .flex_shrink_0()
            .flex()
            .flex_col()
            .child(bar(p))
            .child(div().flex_1().min_h_0().child(shown));
        Some(div().h_full().flex_shrink_0().flex().child(seam).child(island))
    }

    /// How much of the window the sidebar takes, its edge and itself, while it's drawn: the
    /// room right of what's beside the panes (`crate::right_panel`).
    pub(crate) fn chat_details_room(&self, window: &Window, cx: &App) -> f32 {
        let open = settings::get(cx).chat_details.open;
        let pane = self.chat_detailed(cx).filter(|_| open);
        match pane.and_then(|pane| self.shared.read(cx).chat_tabs.card(pane)) {
            Some(_) => theme::GUTTER + self.chat_details_width(window, cx),
            None => 0.,
        }
    }

    /// How wide the sidebar is: as its edge is being dragged, or as a person left it, or as it
    /// comes.
    fn chat_details_width(&self, window: &Window, cx: &App) -> f32 {
        let set = settings::get(cx).chat_details.width;
        self.fitted(self.chat_details_dragged.or(set).unwrap_or(WIDTH), window, cx)
    }

    /// `width` within the sidebar's limits and what leaves the panes their room beside it, right
    /// of the left gutter and the sidebar there, but never narrower than the narrowest.
    fn fitted(&self, width: f32, window: &Window, cx: &App) -> f32 {
        let sidebar = if self.sidebar_open { self.sidebar_width(cx) } else { 0. };
        let left = theme::GUTTER + sidebar;
        let room = window.viewport_size().width.as_f32() - left - PANES_ROOM - 2. * theme::GUTTER;
        width.min(room.min(WIDEST)).max(NARROWEST)
    }

    pub(super) fn resize_chat_details(
        &mut self,
        event: &DragMoveEvent<ChatDetailsResize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let edge = window.viewport_size().width.as_f32() - theme::GUTTER * 1.5;
        let width = self.fitted(edge - event.event.position.x.as_f32(), window, cx);
        if self.chat_details_dragged != Some(width) {
            self.chat_details_dragged = Some(width);
            cx.notify();
        }
    }

    /// Whether the sidebar's edge is being dragged.
    pub(super) fn holds_chat_details(&self) -> bool {
        self.chat_details_dragged.is_some()
    }

    /// Saves the width the sidebar's edge was dragged to, once it's let go.
    pub(super) fn let_go_of_chat_details(&mut self, cx: &mut Context<Self>) {
        if let Some(width) = self.chat_details_dragged.take() {
            settings::update(cx, |settings| settings.chat_details.width = Some(width));
        }
    }
}
