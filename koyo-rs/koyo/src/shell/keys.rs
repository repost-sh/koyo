//! Where the keyboard is among the panes, which only the person moves (`docs/sidebar.md`
//! 9), and the pane they're in, which has the keyboard or had it last.
//!
//! It goes to a pane when they press in it, as its view takes it then, or when they ask for
//! its tab: picked, opened, switched to, or come back to (`Shell::keys_to_shown_tab`). Not to
//! a chat's prompt, though: moving to a chat, however it's done, leaves the keyboard at the
//! window, and the prompt has it once they press in it, or in a chat they've just opened to
//! type in (`Shell::keys_to_new_tab`). It leaves a pane when they press anything that takes
//! no keyboard, as the window's root takes it then (the chat's background, the sidebar, the
//! glass; a button leaves it where it was, `crate::button`), and when what had it stops being
//! shown, as another space, project or worktree shown instead does (`on_focus_lost` in
//! `Shell::new`). At the window, the window's own keys work and nothing is typed into.
//!
//! What the person asks for is told to the keyboard's holder as it's asked, with what they
//! asked (`docs/keyboard.md`): the holder moves `AppKit`'s first responder into a page or out
//! of it to match. A tab shown again gives the keyboard back to the page that had it as it was
//! left, the page's own or its `DevTools`, which GPUI's focus alone can't tell apart.

use gpui_kit::{App, Context, Entity, FocusHandle, Focusable as _, Window};

use super::{Shared, Shell};
use crate::browser::BrowserView;
use crate::keyboard::{self, Cause, Intent, Part, Surface};
use crate::model::{Content, Pane, PaneKind, Spot, ViewerFile, Win};

/// What's still to happen to the keyboard, between what the person did and the frame that
/// settles it.
#[derive(Default)]
pub(crate) struct Handing {
    /// The tab, by its first pane, that takes the keyboard as it's next drawn
    /// (`Shell::keys_to_shown_tab`), and whether a chat's prompt may: one just opened only.
    to: Option<(u64, bool)>,
    /// While the Settings tab is shown, whether a pane had the keyboard as it opened.
    left: Option<bool>,
    /// What the person asked for that hands it over, if they asked: else it's the tab shown.
    intent: Option<Intent>,
    /// Where the panes that went without the person closing them since the last frame took the
    /// keyboard (`Shell::keys_from_gone`).
    gone: Vec<FocusHandle>,
}

impl Shell {
    /// Shows the tab holding pane `id`, wherever it is, a checkout's, a pinned page's or a
    /// loose one's, and gives the pane the keyboard, a chat's excepted; false when no such
    /// pane is open.
    pub(crate) fn focus_pane(
        &mut self,
        id: u64,
        intent: Intent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let by = self.win;
        let shown = self.shared.update(cx, |shared, cx| {
            let shown = shared.select_tab_holding(by, id, cx);
            if shown && shared.workspace.enter_pane(id) {
                cx.notify();
            }
            shown
        });
        if !shown {
            return false;
        }
        self.right_panel.leave();
        self.follow_selection(window, cx);
        self.make_shown(window, cx);
        let shared = self.shared.read(cx);
        let terminal = shared.workspace.pane(id).and_then(Pane::drawn_terminal);
        let keys = (shared.workspace.pane(id))
            .filter(|pane| !pane.is_hosted_chat())
            .and_then(|pane| Some((shared.keys_of(pane, cx)?, surface_of(pane, cx))));
        let asked = Cause::Intent(intent);
        match keys {
            Some((keys, surface)) => {
                keyboard::set(window, surface, asked);
                window.focus(&keys, cx);
            }
            None if terminal.is_some() => {}
            None => {
                keyboard::set(window, Surface::Gpui(Part::Window), asked);
                window.focus(&self.focus, cx);
            }
        }
        cx.notify();
        true
    }

    /// Shows the tab holding pane `id` and gives it the keyboard, as a press on its row or its
    /// tile does, wherever it is: a checkout's tab in its checkout, a pinned page over the
    /// space shown, a loose page in its space. The one way a tab is shown when asked for, by
    /// the sidebar, ⌃⇥ or the launcher, so a page goes the same way whichever kind of tab it's
    /// in. False when no such pane is open.
    pub(crate) fn show_tab_holding(&mut self, id: u64, cx: &mut Context<Self>) -> bool {
        let by = self.win;
        let shown = (self.shared).update(cx, |shared, cx| shared.select_tab_holding(by, id, cx));
        if shown {
            self.keys_to_shown_tab(cx);
        } else {
            self.keys.intent = None;
        }
        shown
    }

    /// Shows the tab at `tab` of the checkout at `branch` of `project`, as a press on its row
    /// does: one of its panes takes the keyboard.
    pub(crate) fn pick_tab(
        &mut self,
        project: usize,
        branch: usize,
        tab: usize,
        cx: &mut Context<Self>,
    ) {
        let key = (self.shared.read(cx).workspace)
            .tab((project, branch, tab))
            .map(|tab| tab.first().id);
        if let Some(key) = key {
            self.show_tab_holding(key, cx);
        }
    }

    /// The person pressed in pane `id`, or gave it the keyboard: they're in it from now on, and
    /// what follows the pane they're in, as the sidebar's address does, is drawn again.
    /// They're no longer in the Environment panel.
    pub(crate) fn enter_pane(&mut self, id: u64, cx: &mut Context<Self>) {
        let left_panel = self.right_panel.leave();
        let entered = self.shared.update(cx, |shared, cx| {
            let entered = shared.workspace.enter_pane(id);
            if entered {
                cx.notify();
            }
            entered
        });
        if entered || left_panel {
            cx.notify();
        }
    }

    /// The tab shown takes the keyboard, as the person asked by picking it, switching to it
    /// or coming back to it: as its panes have their views, at the window's next frame, unless
    /// another tab shows first or it has nothing that takes a keyboard. A chat takes none: its
    /// prompt has the keyboard once they press in it.
    pub(crate) fn keys_to_shown_tab(&mut self, cx: &mut Context<Self>) {
        self.keys.to = (self.shared.read(cx).shown_tab_key(self.win)).map(|tab| (tab, false));
        if self.keys.to.is_none() {
            self.keys.intent = None;
        }
        cx.notify();
    }

    /// What the person asked for hands the keyboard to the tab shown next
    /// (`keys_to_shown_tab`), and the keyboard's holder hears it as `intent`.
    pub(crate) fn intend(&mut self, intent: Intent) {
        self.keys.intent = Some(intent);
    }

    /// The tab of `kind` the person just opened takes the keyboard, a chat's prompt too, as
    /// it's opened to type in; a terminal does once it's open (`open_terminal`).
    pub(super) fn keys_to_new_tab(&mut self, kind: PaneKind, cx: &mut Context<Self>) {
        if kind != PaneKind::Terminal {
            self.intend(Intent::NewTab);
            let shown = self.shared.read(cx).shown_tab_key(self.win);
            self.keys.to = shown.map(|tab| (tab, kind == PaneKind::Chat));
            cx.notify();
        }
    }

    /// A pane that took the keyboard in `keys` went without the person closing it, as a
    /// terminal's tab goes when its daemon says the terminal closed: with the keyboard in it,
    /// what shows in its place has it, as when a tab is closed with the keyboard in it. The
    /// window's next frame settles it, GPUI's focus still where it was until then.
    pub(crate) fn keys_from_gone(&mut self, keys: FocusHandle) {
        self.keys.gone.push(keys);
    }

    /// The tab asked to take the keyboard (`keys_to_shown_tab`) takes it as the workspace draws
    /// it, and so does the tab shown in place of a pane gone with the keyboard in it
    /// (`keys_from_gone`): the keyboard's holder is told so, with what the person asked if they
    /// did (`intend`), and GPUI's focus follows. It goes to the page the tab had it in as it was
    /// left, its own, its `DevTools`' or the Editor's; else to the pane the person was in, the
    /// Editor or a viewer among them, else to the tab's first terminal, chat, page or device. A
    /// chat that wasn't just opened leaves the keyboard where it is.
    pub(super) fn tab_takes_keys(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let gone = std::mem::take(&mut self.keys.gone);
        if self.keys.to.is_none() && gone.iter().any(|keys| keys.contains_focused(window, cx)) {
            self.keys.to = (self.shared.read(cx).shown_tab_key(self.win)).map(|tab| (tab, false));
        }
        let Some((to, prompt)) = self.keys.to else {
            self.keys.intent = None;
            return;
        };
        self.keys.to = None;
        let cause = self
            .keys
            .intent
            .take()
            .map_or(Cause::TabShown, Cause::Intent);
        let shared = self.shared.read(cx);
        let Some(tab) = (shared.workspace.tab_shown(self.win)).filter(|tab| tab.first().id == to)
        else {
            return;
        };
        if let Some(Surface::Page(page)) = keyboard::tab_shown(window, to)
            && let Some((id, view)) = page_in(&tab.panes(), page, cx)
        {
            let focus = view.focus_handle(cx);
            cx.defer_in(window, move |this, window, cx| {
                keyboard::set(window, Surface::Page(page), cause);
                window.focus(&focus, cx);
                this.enter_pane(id, cx);
            });
            return;
        }
        let theirs = Some(tab.current());
        let mut panes: Vec<_> = (tab.panes().into_iter())
            .filter_map(|pane| Some((takes_keys_after(pane.kind())?, pane)))
            .collect();
        panes.sort_by_key(|(after, _)| *after);
        let Some((pane, keys)) = (theirs.into_iter())
            .chain(panes.into_iter().map(|(_, pane)| pane))
            .find_map(|pane| Some((pane, shared.keys_of(pane, cx)?)))
        else {
            return;
        };
        if pane.is_hosted_chat() && !prompt {
            return;
        }
        let (id, surface) = (pane.id, surface_of(pane, cx));
        cx.defer_in(window, move |this, window, cx| {
            keyboard::set(window, surface, cause);
            window.focus(&keys, cx);
            this.enter_pane(id, cx);
        });
    }

    /// The window shows the Settings tab this frame while `settings`. The Settings tab shown
    /// over a tab takes the keyboard from the pane that had it, which is no longer drawn; once
    /// it closes, the tab shown has it again if a pane had it as the Settings tab came.
    pub(super) fn keys_follow_settings(
        &mut self,
        settings: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        keyboard::key_state(window);
        match (!settings, self.keys.left) {
            (false, None) => {
                let shared = self.shared.read(cx);
                let held = (shared.workspace).locate(|pane| shared.has_keyboard(pane, window, cx));
                self.keys.left = Some(!self.focus.is_focused(window) && held.is_some());
            }
            (true, Some(had)) => {
                self.keys.left = None;
                if had && self.keys.to.is_none() {
                    let shown = self.shared.read(cx).shown_tab_key(self.win);
                    self.keys.to = shown.map(|tab| (tab, false));
                }
            }
            _ => {}
        }
    }
}

impl Shared {
    /// Makes the tab holding pane `id` the one shown, wherever it is, a loose page's space
    /// coming to show with it in the main window unless the space shown lists it. Whether there's
    /// such a tab. One another window holds that `by` doesn't list shows there instead, brought in
    /// front.
    fn select_tab_holding(&mut self, by: Win, id: u64, cx: &mut Context<Self>) -> bool {
        let Some(located) = self.workspace.locate(|pane| pane.id == id) else {
            return false;
        };
        if !self.workspace.lists(by, located.spot) {
            let holder = self.workspace.holder_of(located.spot);
            if self.workspace.show_tab(holder, located.spot, located.tab) {
                cx.notify();
            }
            self.bring_in_front(holder, cx);
            return false;
        }
        if let Spot::Loose(space, _) = located.spot
            && by == Win::Main
            && !self.workspace.lists_loose_of(space)
        {
            self.show_space_known_by(space, cx);
        }
        let shown = self.workspace.show_tab(by, located.spot, located.tab);
        if shown {
            cx.notify();
        }
        shown
    }

    /// What takes the keyboard for `pane`: its chat's, its terminal's, its page's, its
    /// Editor's or its viewer's view, once that's made, the agent desktop's or a device's.
    fn keys_of(&self, pane: &Pane, cx: &App) -> Option<FocusHandle> {
        Some(match &pane.content {
            Content::Chat(_) => self.chat_tabs.view(pane.id)?.focus_handle(cx),
            Content::Terminal(_) | Content::TerminalGroup(_) | Content::CliChat(_) => self
                .terminals
                .view(pane.drawn_terminal()?)?
                .focus_handle(cx),
            Content::Browser(browser) => browser.view()?.focus_handle(cx),
            Content::Desktop(view) => view.as_ref()?.read(cx).focus_handle().clone(),
            Content::Device(device) => device.view()?.read(cx).focus_handle().clone(),
            Content::Launcher => self.launchers.view(pane.id)?.read(cx).focus_handle(cx),
            Content::Editor(view) => view.as_ref()?.focus_handle(cx),
            Content::Viewer(ViewerFile::Open(viewer)) => {
                viewer.read(cx).viewer().read(cx).focus_handle(cx)
            }
            Content::Viewer(ViewerFile::Unopened(_)) => return None,
        })
    }

    /// The pane of the shown tab the person is in: the one with the keyboard, or, while the
    /// sidebar, a dialog or another window has it, the one they were in last (`Tab::current`),
    /// the tab's first until they've been in any.
    pub(crate) fn focused_pane(&self, by: Win, window: &Window, cx: &App) -> Option<u64> {
        let tab = self.workspace.tab_shown(by)?;
        (self.pane_with_keyboard(by, window, cx)).or_else(|| Some(tab.current().id))
    }

    /// The pane of the shown tab that has the keyboard now, if one does.
    pub(super) fn pane_with_keyboard(&self, by: Win, window: &Window, cx: &App) -> Option<u64> {
        let panes = self.workspace.tab_shown(by)?.panes();
        panes
            .into_iter()
            .find(|pane| self.has_keyboard(pane, window, cx))
            .map(|pane| pane.id)
    }

    /// Whether `pane` has the keyboard now.
    fn has_keyboard(&self, pane: &Pane, window: &Window, cx: &App) -> bool {
        (self.keys_of(pane, cx)).is_some_and(|keys| keys.contains_focused(window, cx))
    }

    /// The tab shown, by its first pane.
    pub(crate) fn shown_tab_key(&self, by: Win) -> Option<u64> {
        Some(self.workspace.tab_shown(by)?.first().id)
    }
}

/// Where a pane of `kind` comes among a tab's panes when the tab shown hands the keyboard to
/// the first that takes it, the pane the person was in aside (`Shell::tab_takes_keys`): its
/// launchers and terminals first, then its chats, its pages and its devices. The Editor, a
/// viewer and the agent desktop take it only as the pane the person was in.
fn takes_keys_after(kind: PaneKind) -> Option<u8> {
    match kind {
        PaneKind::Launcher | PaneKind::Terminal | PaneKind::TerminalGroup => Some(0),
        PaneKind::Chat => Some(1),
        PaneKind::Browser => Some(2),
        PaneKind::Device => Some(3),
        PaneKind::Editor | PaneKind::Viewer | PaneKind::Desktop => None,
    }
}

/// What has the keyboard when `pane` has it: its page, or GPUI's view for anything else.
fn surface_of(pane: &Pane, cx: &App) -> Surface {
    match pane.page_within(cx) {
        Some(browser) => Surface::Page(browser.read(cx).page_id()),
        None => Surface::Gpui(Part::Pane(pane.id)),
    }
}

/// The pane among `panes` showing the page known by `page`, its own, the Editor's, or its
/// `DevTools`', and the page's view.
fn page_in(panes: &[&Pane], page: u64, cx: &App) -> Option<(u64, Entity<BrowserView>)> {
    let is = |view: &Entity<BrowserView>| view.read(cx).page_id() == page;
    let own = |pane: &&&Pane| pane.page_within(cx).is_some_and(is);
    if let Some(pane) = panes.iter().find(own) {
        return Some((pane.id, pane.page_within(cx)?.clone()));
    }
    panes.iter().find_map(|pane| {
        let tools = pane.view()?.read(cx).devtools()?.clone();
        is(&tools).then_some((pane.id, tools))
    })
}

#[cfg(test)]
mod tests;
