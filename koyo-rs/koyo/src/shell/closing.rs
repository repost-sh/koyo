//! Closing tabs and panes of any kind, wherever they are, asking first about what a terminal
//! runs, a chat at work and a page that asks to confirm leaving, the Editor's among them: a
//! pane out of its split or with its tab, a tab kept to open again, and a page's `DevTools`
//! with it.

use gpui_kit::{App, Context, Entity, PromptLevel, WeakEntity, Window};

use super::{Shared, Shell, leaving};
use crate::browser::{BrowserView, Dock};
use crate::model::{ClosedFrom, ClosedPane, ClosedTab, Pane, Spot, Tab, TermRef, Win};

/// What closing panes needs agreed first, and what it loses.
pub(crate) struct ToAsk {
    /// Their terminals, which end.
    terminals: Vec<TermRef>,
    /// The titles of their chats at work, which stop.
    chats: Vec<String>,
    /// Their pages, as Chrome asks a window's (`leaving.rs`).
    pages: Vec<WeakEntity<BrowserView>>,
    /// The keyboard is in one of them: what shows in their place has it then.
    typing: bool,
}

impl ToAsk {
    /// The titles of the chats at work closing stops.
    pub(crate) fn chats(&self) -> &[String] {
        &self.chats
    }

    /// The terminals the person's closing ends.
    pub(crate) fn terminals(&self) -> &[TermRef] {
        &self.terminals
    }
}

/// Asks `question`, and does `then` if the person answers `action`.
pub(crate) fn confirm(
    question: &str,
    detail: &str,
    action: &str,
    then: impl FnOnce(&mut Shell, &mut Window, &mut Context<Shell>) + 'static,
    window: &mut Window,
    cx: &mut Context<Shell>,
) {
    let answer = window.prompt(
        PromptLevel::Warning,
        question,
        Some(detail),
        &[action, "Cancel"],
        cx,
    );
    cx.spawn_in(window, async move |this, cx| {
        if answer.await == Ok(0) {
            this.update_in(cx, then).ok();
        }
    })
    .detach();
}

impl Shell {
    /// Closes pane `id`, and its tab when it's the tab's only pane, asking first when its
    /// terminal runs something, its chat is at work or its page asks to confirm leaving, keeping
    /// it to bring back. Its terminal ends, and its chat stops.
    pub fn close_pane(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>) {
        let ask = self.shared.read(cx).to_ask(
            self.win,
            self.shared.read(cx).workspace.pane(id).as_slice(),
            window,
            cx,
        );
        let close = move |shell: &mut Self, cx: &mut Context<Self>| {
            (shell.shared).update(cx, |shared, cx| shared.close_pane_kept(id, cx));
        };
        self.ask_then(ask, close, window, cx);
    }

    /// What Close Tab (⌘W) closes in a checkout's tab: the Environment panel while the person is
    /// in it; else, in a split, the pane the person is in, the others staying; alone, the tab.
    /// While the Editor has the keyboard its workbench is offered ⌘W first, and closes what's in
    /// front in it.
    pub(super) fn close_current(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.in_panel(cx) {
            self.set_environment_panel_open(false, cx);
            return;
        }
        let Some(at) = self.shared.read(cx).workspace.shown_tab(self.win) else {
            return;
        };
        match self.shared.read(cx).workspace.tab(at) {
            Some(tab @ Tab::Split(_)) => {
                let id = tab.current().id;
                self.close_pane(id, window, cx);
            }
            Some(Tab::Single(_)) => self.close_tab_at(at, window, cx),
            None => {}
        }
    }

    /// Closes the tab at `at`, as `(project, branch, tab)`, asking first when its terminals
    /// run something, its chats are at work or its pages ask to confirm leaving. Its terminals end, and its chats stop.
    pub fn close_tab_at(
        &mut self,
        at: (usize, usize, usize),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(tab) = self.shared.read(cx).workspace.tab(at) else {
            return;
        };
        let ask = (self.shared.read(cx)).to_ask(self.win, &tab.panes(), window, cx);
        let id = tab.first().id;
        let close = move |shell: &mut Self, cx: &mut Context<Self>| {
            if let Some((at, _)) = (shell.shared.read(cx).workspace).find_pane(|pane| pane.id == id)
            {
                (shell.shared).update(cx, |shared, cx| shared.close_tab_now(at, cx));
            }
        };
        self.ask_then(ask, close, window, cx);
    }

    /// Ends the terminals of what's closing and does `close`, asking first about what's running
    /// in them, then about its chats at work, then its pages whether the person may leave them:
    /// once it's agreed, and they may. With the keyboard in it, what shows in its place has the
    /// keyboard.
    pub(super) fn ask_then(
        &mut self,
        ToAsk { terminals, chats, pages, typing }: ToAsk,
        close: impl FnOnce(&mut Self, &mut Context<Self>) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let asked = terminals.clone();
        let then = move |shell: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
            let close = move |shell: &mut Self, cx: &mut Context<Self>| {
                (shell.shared).update(cx, |shared, cx| shared.end_terminals(&terminals, cx));
                close(shell, cx);
                if typing {
                    shell.keys_to_shown_tab(cx);
                }
            };
            let ask_pages = move |shell: &mut Self, _: &mut Window, cx: &mut Context<Self>| {
                shell.ask_pages_then(pages, close, cx);
            };
            shell.ask_to_stop_chats(&chats, ask_pages, window, cx);
        };
        self.ask_to_end_terminals(&asked, then, window, cx);
    }

    /// Does `then` once the person has agreed to stop `chats`, the titles of the chats at work a
    /// close stops, or at once when there are none.
    fn ask_to_stop_chats(
        &mut self,
        chats: &[String],
        then: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (question, detail) = match chats {
            [] => return then(self, window, cx),
            [title] => (
                format!("Close {title}?"),
                "It's working. Closing stops it.".to_owned(),
            ),
            several => (
                format!("Close {} chats?", several.len()),
                format!("{} are working. Closing stops them.", several.join(" · ")),
            ),
        };
        confirm(&question, &detail, "Close", then, window, cx);
    }
}

impl Shared {
    /// What closing `panes` needs agreed first, with the keyboard in one of them or not.
    pub(crate) fn to_ask(&self, by: Win, panes: &[&Pane], window: &Window, cx: &App) -> ToAsk {
        let typing = self.pane_with_keyboard(by, window, cx);
        ToAsk {
            terminals: panes
                .iter()
                .flat_map(|pane| pane.shells())
                .cloned()
                .collect(),
            chats: self.chats_closing_stops(panes, cx),
            pages: leaving::pages(panes.iter().copied(), cx),
            typing: typing.is_some_and(|typing| panes.iter().any(|pane| pane.id == typing)),
        }
    }

    /// Closes pane `id`, wherever it is, without asking: out of its split, or with its tab when
    /// it's a checkout tab's only pane. Detached `DevTools` close for their page, and a page's
    /// `DevTools` close with it. A pinned page's page closes and stays pinned, to open again from
    /// its tile; a loose page's is gone with its tab.
    pub(crate) fn close_pane_now(&mut self, id: u64, cx: &mut Context<Self>) {
        let Some(located) = self.workspace.locate(|pane| pane.id == id) else {
            return;
        };
        let a_page = located.tab == id;
        match located.spot {
            Spot::Pinned if a_page => self.close_pinned(id, cx),
            Spot::Loose(..) if a_page => self.close_loose(id, cx),
            _ => {
                self.let_pane_go(id, cx);
                self.workspace.remove_pane(id);
            }
        }
        cx.notify();
    }

    /// Closes pane `id` as [`Shared::close_pane_now`] does, as the person or a client closes one:
    /// a checkout's pane kept to bring back where it was, out of its split, or with its tab when
    /// it's the tab's only pane, the tab kept. The number it's kept by.
    pub(crate) fn close_pane_kept(&mut self, id: u64, cx: &mut Context<Self>) -> Option<u64> {
        let located = self.workspace.locate(|pane| pane.id == id)?;
        let Spot::Checkout(project, branch, at) = located.spot else {
            self.close_pane_now(id, cx);
            return None;
        };
        if let Some(Tab::Single(_)) = self.workspace.tab((project, branch, at)) {
            return self.close_tab_now((project, branch, at), cx);
        }
        self.let_pane_go(id, cx);
        let unit = &mut self.workspace.projects[project].branches[branch];
        let checkout = unit.id.clone();
        let taken = unit
            .tabs_mut()
            .get_mut(at)
            .and_then(|tab| tab.take_kept(id));
        let kept = taken.map(|(pane, taken)| {
            let closed = ClosedPane {
                checkout,
                at,
                pane,
                taken,
            };
            self.workspace.remember_closed_pane(closed, cx)
        });
        cx.notify();
        kept
    }

    /// Lets go of what closing pane `id` ends with it: its page's `DevTools`.
    fn let_pane_go(&mut self, id: u64, cx: &mut Context<Self>) {
        let view = self
            .workspace
            .pane(id)
            .and_then(|pane| pane.view().cloned());
        if let Some(view) = view {
            self.let_devtools_go(view, cx);
        }
    }

    /// Closes the tab at `at`, as `(project, branch, tab)`, without asking, and
    /// the detached `DevTools` of its pages wherever they are, keeping it to open again: the
    /// number it's kept by.
    pub(crate) fn close_tab_now(
        &mut self,
        at: (usize, usize, usize),
        cx: &mut Context<Self>,
    ) -> Option<u64> {
        let (project, branch, _) = at;
        let tab = self.workspace.tab(at)?;
        let panes: Vec<_> = tab
            .panes()
            .into_iter()
            .map(|pane| (pane.id, pane.view().cloned()))
            .collect();
        for view in panes.iter().filter_map(|(_, view)| view.clone()) {
            self.let_devtools_go(view, cx);
        }
        let unit = &self.workspace.projects[project].branches[branch];
        let from = ClosedFrom::Checkout(unit.id.clone());
        let now = panes.iter().find_map(|(id, _)| unit.tab_with(*id));
        let closed =
            now.and_then(|now| Some((now, self.workspace.close_tab(project, branch, now)?)));
        let kept = closed.map(|(now, tab)| {
            let closed = ClosedTab { from, at: now, tab };
            self.workspace.remember_closed(closed, cx)
        });
        cx.notify();
        kept
    }

    /// The `DevTools` of `view`'s page, or `view`'s own when it's a page, close; detached,
    /// their pane goes too.
    pub(super) fn let_devtools_go(&mut self, view: Entity<BrowserView>, cx: &mut Context<Self>) {
        let page = view.read(cx).inspected().cloned().unwrap_or(view);
        let detached = page.read(cx).devtools_dock() == Some(Dock::Detached);
        let tools = page.read(cx).devtools().cloned().filter(|_| detached);
        page.update(cx, BrowserView::close_devtools);
        if let Some(tools) = tools {
            self.remove_browser_pane(&tools, cx);
        }
    }
}
