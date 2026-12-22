//! What a person can see of the panes' views: a chat or a terminal is in sight while its pane is
//! in the tab they see in the window holding it ([`Shared::tab_seen`]). Out of sight, a chat keeps
//! up with nothing its thread does, and a terminal makes no frames of the output it takes in; seen
//! again, each shows what it is now. Each window decides for the views of the tabs it holds alone,
//! so a view torn off with its tab follows the window it's in. A view is told only when that
//! changes, by what's kept of it beside it, which reading the shared state finds without writing
//! it, as the window draws.

use gpui_kit::{App, Context, Entity, Window};

use super::{Shared, Shell};
use crate::browser::BrowserView;
use crate::model::{Tab, TermRef, Win};

impl Shell {
    /// Whether the window counts as seen for what it shows: it's on screen ([`crate::sight`]) and
    /// no page it holds fills it full screen.
    pub(crate) fn window_shows(&self, window: &Window, cx: &mut App) -> bool {
        let fills = crate::browser::fullscreen::fills_window(window, &self.pages_held(), cx);
        crate::sight::window_seen(window) && !fills
    }

    /// Which pages the window holds, their tabs: what a page full screen asks of the window it's
    /// in ([`crate::browser::fullscreen`]).
    pub(crate) fn pages_held(&self) -> impl Fn(&Entity<BrowserView>, &App) -> bool + use<> {
        let (shared, by) = (self.shared.clone(), self.win);
        move |page, cx| shared.read(cx).holds_page(by, page)
    }
}

impl Shared {
    /// The tab a person can see in window `by`: the one it shows, while it counts as `seen`
    /// ([`window_shows`]). None while the Settings tab is shown.
    pub(crate) fn tab_seen(&self, by: Win, seen: bool) -> Option<&Tab> {
        self.workspace.tab_shown(by).filter(|_| seen)
    }
}

impl Shell {
    /// Tells the chats and terminals of the tabs the window holds whether they're in sight now,
    /// those whose sight changed.
    pub(super) fn tell_sight(&self, window: &Window, cx: &mut Context<Self>) {
        let seen = self.window_shows(window, cx);
        let (terminals, chats) = {
            let shared = self.shared.read(cx);
            let (by, workspace) = (self.win, &shared.workspace);
            let tab = shared.tab_seen(by, seen);
            let chat_seen = |pane: u64| {
                (workspace.holds_pane(by, pane)).then(|| tab.is_some_and(|tab| tab.has_pane(pane)))
            };
            let terminal_seen = |terminal: &TermRef| {
                (workspace.holds_terminal(by, terminal))
                    .then(|| tab.is_some_and(|tab| tab.draws_terminal(terminal)))
            };
            let terminals = shared.terminals.sight_changed(terminal_seen);
            (terminals, shared.chat_tabs.sight_changed(chat_seen))
        };
        for sighted in terminals {
            sighted.tell(cx);
        }
        for sighted in chats {
            sighted.tell(cx);
        }
    }
}
