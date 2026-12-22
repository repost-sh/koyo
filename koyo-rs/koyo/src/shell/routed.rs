//! What the views behind the panes say, heard by the window holding their pane, whichever window
//! made them: a tab torn off its window takes its views along, and what they say from then on is
//! the new window's to act on. The windows open are the shared state's to know, each by what the
//! tabs and projects call it ([`Win`]), with its shell; what a view says goes to the shell of the
//! window holding the tab its pane is in as it says it, the main window's for a view no pane
//! holds, as the pinned and the loose pages are the main window's.

use gpui_kit::{
    AnyWindowHandle, App, Context, Entity, EventEmitter, Subscription, WeakEntity, Window, WindowId,
};

use super::{Shared, Shell};
use crate::model::{Spot, Win};
use crate::place::HostId;
use koyo_agent::ids::ThreadId;

/// The windows open, each by what the tabs and projects call it, with the shell drawing it.
#[derive(Default)]
pub(crate) struct Windows(Vec<(Win, AnyWindowHandle, WeakEntity<Shell>)>);

impl Shared {
    /// Hears the app's windows close, for [`Shared::window_closed`].
    pub(super) fn hear_windows_close(cx: &mut Context<Self>) -> Subscription {
        let me = cx.weak_entity();
        cx.on_window_closed(move |cx, id| {
            let _ = me.update(cx, |shared, cx| shared.window_closed(id, cx));
        })
    }

    /// Window `win` opened in `handle`, `shell` drawing it.
    pub(crate) fn window_opened(
        &mut self,
        win: Win,
        handle: AnyWindowHandle,
        shell: WeakEntity<Shell>,
    ) {
        self.windows.0.retain(|(open, ..)| *open != win);
        self.windows.0.push((win, handle, shell));
    }

    /// The window with `id` closed: if it's one of the app's, the checkout it selected no longer
    /// reads its changes for it (`held_checkouts.rs`), and what its tabs' views say goes elsewhere.
    pub(crate) fn window_closed(&mut self, id: WindowId, cx: &mut Context<Self>) {
        let closed = (self.windows.0.iter()).position(|(_, handle, _)| handle.window_id() == id);
        if let Some(at) = closed {
            let (win, _, shell) = self.windows.0.remove(at);
            self.forget_selection(win, shell.entity_id(), cx);
        }
    }

    /// Brings window `win` in front, while it's open, a moment from now.
    pub(crate) fn bring_in_front(&self, win: Win, cx: &mut Context<Self>) {
        if let Some((handle, _)) = self.window(win) {
            cx.defer(move |cx| {
                let _ = handle.update(cx, |_, window, _| window.activate_window());
            });
        }
    }

    /// Whether a window but `win` is open: closing `win` leaves the app's tabs drawn somewhere,
    /// or to come back as the main window opens again.
    pub(crate) fn others_open(&self, win: Win) -> bool {
        self.open_windows().any(|open| open != win)
    }

    /// The windows open, by what the tabs and projects call them.
    pub(crate) fn open_windows(&self) -> impl Iterator<Item = Win> + '_ {
        self.windows.0.iter().map(|(win, ..)| *win)
    }

    /// Window `win`, while it's open: its handle and its shell.
    pub(crate) fn window(&self, win: Win) -> Option<(AnyWindowHandle, WeakEntity<Shell>)> {
        (self.windows.0.iter())
            .find(|(open, ..)| *open == win)
            .map(|(_, handle, shell)| (*handle, shell.clone()))
    }

    /// Says `title` and `message` over window `win`, or the main window once `win` is closed:
    /// what couldn't be done that no view of a pane is there to say.
    pub(crate) fn alert_over(&self, win: Win, title: &str, message: &str, cx: &mut App) {
        let Some((window, _)) = self.window(win).or_else(|| self.window(Win::Main)) else {
            return log::warn!("{title}: {message}");
        };
        let said = window.update(cx, |_, window, cx| {
            crate::modal::alert(title.to_owned(), message.to_owned(), window, cx);
        });
        if said.is_err() {
            log::warn!("{title}: {message}");
        }
    }

    /// The window holding the tab of `host`'s thread `id`'s chat, while it's open: the main
    /// window for a chat with no tab.
    pub(crate) fn window_holding_chat(
        &self,
        host: HostId,
        id: &ThreadId,
    ) -> Option<(AnyWindowHandle, WeakEntity<Shell>)> {
        let found = self.workspace.find_chat_pane(host, id);
        self.window_holding(found.map(|(at, _)| Spot::Checkout(at.0, at.1, at.2)))
    }

    /// The window holding the tab at `spot`, while it's open: the main window for a spot no tab
    /// is at.
    fn window_holding(&self, spot: Option<Spot>) -> Option<(AnyWindowHandle, WeakEntity<Shell>)> {
        self.window(spot.map_or(Win::Main, |spot| self.workspace.holder_of(spot)))
    }
}

impl Shell {
    /// Has the shared state know the window is open, drawn by this shell, until it closes
    /// (`Shared::window_closed`): what the views of the tabs it holds say is heard here. And has
    /// the shell follow the shared state as it is now, which changed before the shell was there
    /// to hear it, as the hooks it set up hear only what comes after.
    pub(super) fn held_open(&self, window: &Window, cx: &mut Context<Self>) {
        let (win, handle, shell) = (self.win, window.window_handle(), cx.weak_entity());
        self.shared
            .update(cx, |shared, _| shared.window_opened(win, handle, shell));
        cx.notify();
    }
}

/// What `view` says, heard by `heard` on the shell of the window holding the tab `pane` finds it
/// in as it says it, while that window's open; for as long as the subscription's held.
pub(crate) fn heard_where_held<V, E>(
    shared: &Entity<Shared>,
    view: &Entity<V>,
    pane: impl Fn(&Shared, &Entity<V>, &App) -> Option<Spot> + 'static,
    mut heard: impl FnMut(&mut Shell, &Entity<V>, &E, &mut Window, &mut Context<Shell>) + 'static,
    cx: &mut App,
) -> Subscription
where
    V: EventEmitter<E> + 'static,
    E: 'static,
{
    let shared = shared.downgrade();
    cx.subscribe(view, move |view, event, cx| {
        let Some(shared) = shared.upgrade() else {
            return;
        };
        let holding = {
            let shared = shared.read(cx);
            shared.window_holding(pane(shared, &view, cx))
        };
        let Some((handle, shell)) = holding else {
            return;
        };
        let _ = handle.update(cx, |_, window, cx| {
            shell.update(cx, |shell, cx| heard(shell, &view, event, window, cx))
        });
    })
}
