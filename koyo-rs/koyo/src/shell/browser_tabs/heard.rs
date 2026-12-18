//! What a page says, heard twice: what it says of itself, its title, its visits and its
//! session, by the app once whichever window holds its tab; what it asks of a window, a tab
//! opened beside it, to be shown or closed, by the window holding its tab (`routed.rs`).

use gpui_kit::{App, Context, Entity, Window};

use super::super::{Shared, Shell, heard_where_held};
use crate::browser::{BrowserEvent, BrowserView};

impl Shell {
    /// Has what the page `view` says of itself heard by the app, and what it asks of a window by
    /// the window holding its pane, whichever that is (`routed.rs`), for as long as the page's
    /// there.
    pub(super) fn hear_page(&self, view: &Entity<BrowserView>, cx: &mut Context<Self>) {
        let showing = |shared: &Shared, view: &Entity<BrowserView>, _: &App| {
            shared.locate_view(view).map(|located| located.spot)
        };
        heard_where_held(&self.shared, view, showing, Self::browser_event, cx).detach();
        self.shared.update(cx, |_, cx| {
            cx.subscribe(view, |shared, view, event, cx| {
                shared.page_said(&view, event, cx);
            })
            .detach();
        });
    }

    fn browser_event(
        &mut self,
        view: &Entity<BrowserView>,
        event: &BrowserEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            BrowserEvent::OpenTab(url) => {
                drop(self.open_beside(view, None, url.clone(), window, cx));
            }
            BrowserEvent::GoToTab(url) => {
                let opened = self.open_beside(view, None, url.clone(), window, cx);
                let shared = self.shared.read(cx);
                if let Some(pane) = opened.and_then(|opened| shared.pane_showing(&opened)) {
                    self.show_tab_holding(pane, cx);
                }
            }
            BrowserEvent::Adopted { pane, url, active } => {
                self.tab_adopted(view, *pane, url.clone(), *active, window, cx);
            }
            BrowserEvent::Activate => self.tab_asked_for(view, cx),
            BrowserEvent::AsksToLeave => self.page_asks_to_leave(view, window, cx),
            BrowserEvent::ClosedItself => self.page_closed_itself(view, cx),
            BrowserEvent::Detach(tools) => self.detach_devtools(view, tools, cx),
            BrowserEvent::Changed
            | BrowserEvent::Visited(_)
            | BrowserEvent::Searched(_)
            | BrowserEvent::SessionChanged
            | BrowserEvent::Undock(_)
            | BrowserEvent::Closed => {}
        }
    }
}

impl Shared {
    /// What the page `view` says of itself, heard once for the app whichever window holds its
    /// tab: it changed, and its tab follows it and the history keeps its title and icon; it was
    /// visited or searched from; its session changed, which the window file keeps; its `DevTools`
    /// went back into it, or closed. What it asks of a window is that window's
    /// (`Shell::browser_event`).
    fn page_said(
        &mut self,
        view: &Entity<BrowserView>,
        event: &BrowserEvent,
        cx: &mut Context<Self>,
    ) {
        match event {
            BrowserEvent::Changed => {
                self.follow_page(view, cx);
                self.note_page(view, cx);
            }
            BrowserEvent::Visited(visit) => self.note_visit(view, visit, cx),
            BrowserEvent::Searched(words) => self.note_search(view, words, cx),
            BrowserEvent::SessionChanged => self.keep_window(cx),
            BrowserEvent::Undock(tools) => self.remove_browser_pane(tools, cx),
            BrowserEvent::Closed if view.read(cx).is_inspector() => {
                self.remove_browser_pane(view, cx);
            }
            BrowserEvent::Closed
            | BrowserEvent::OpenTab(_)
            | BrowserEvent::GoToTab(_)
            | BrowserEvent::Adopted { .. }
            | BrowserEvent::Activate
            | BrowserEvent::AsksToLeave
            | BrowserEvent::ClosedItself
            | BrowserEvent::Detach(_) => {}
        }
    }
}
