//! Closing tabs and panes of any kind, wherever they are, asking first about a file's unsaved
//! edits, what a terminal runs and a chat at work: a pane out of its split or with its tab, a
//! tab kept to open again, and a page's `DevTools` with it.

use gpui_kit::{App, Context, Entity, PromptLevel, WeakEntity, Window};

use super::{Shell, leaving};
use crate::browser::{BrowserView, Dock};
use crate::files::{self, FileEditor, FilePane};
use crate::model::{ClosedFrom, ClosedTab, Pane, Spot, Tab};

/// What closing panes needs agreed first, and what it loses.
pub(crate) struct ToAsk {
    /// Their files with unsaved edits.
    files: Vec<Entity<FilePane>>,
    /// Their terminals, which end.
    terminals: Vec<u64>,
    /// The titles of their chats at work, which stop.
    chats: Vec<String>,
    /// Their pages, as Chrome asks a window's (`leaving.rs`).
    pages: Vec<WeakEntity<BrowserView>>,
    /// The keyboard is in one of them: what shows in their place has it then.
    typing: bool,
}

impl ToAsk {
    /// The paths of the files whose unsaved edits closing discards.
    pub(crate) fn unsaved_paths(&self, cx: &App) -> Vec<String> {
        (self.files.iter())
            .map(|file| file.read(cx).path.display().to_string())
            .collect()
    }

    /// The titles of the chats at work closing stops.
    pub(crate) fn chats(&self) -> &[String] {
        &self.chats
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
    /// What closing `panes` needs agreed first, with the keyboard in one of them or not.
    pub(crate) fn to_ask(&self, panes: &[&Pane], window: &Window, cx: &App) -> ToAsk {
        let typing = self.pane_with_keyboard(window, cx);
        ToAsk {
            files: (panes.iter())
                .filter_map(|pane| pane.file())
                .filter(|file| file.read(cx).unsaved().is_some())
                .cloned()
                .collect(),
            terminals: panes.iter().filter_map(|pane| pane.shell()).collect(),
            chats: self.chats_closing_stops(panes, cx),
            pages: leaving::pages(panes.iter().copied()),
            typing: typing.is_some_and(|typing| panes.iter().any(|pane| pane.id == typing)),
        }
    }

    /// Closes pane `id`, and its tab when it's the tab's only pane, asking first when its
    /// file has unsaved edits, its terminal runs something, its chat is at work or its page asks
    /// to confirm leaving. Its terminal ends, and its chat stops.
    pub fn close_pane(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>) {
        let ask = self.to_ask(self.workspace.pane(id).as_slice(), window, cx);
        let close = move |shell: &mut Self, cx: &mut Context<Self>| shell.close_pane_now(id, cx);
        self.ask_then(ask, close, window, cx);
    }

    /// Closes pane `id`, wherever it is, whatever its file has: out of its split, or with its
    /// tab when it's a checkout tab's only pane. Detached `DevTools` close for their page, and
    /// a page's `DevTools` close with it. A pinned page's page closes and stays pinned, to open
    /// again from its tile; a loose page's is gone with its tab.
    pub(crate) fn close_pane_now(&mut self, id: u64, cx: &mut Context<Self>) {
        let Some(located) = self.workspace.locate(|pane| pane.id == id) else {
            return;
        };
        let a_page = located.tab == id;
        match located.spot {
            Spot::Pinned if a_page => self.close_pinned(id, cx),
            Spot::Loose(_) if a_page => self.close_loose(id, cx),
            _ => {
                let view = self.workspace.pane(id).and_then(|pane| pane.view().cloned());
                if let Some(view) = view {
                    self.let_devtools_go(view, cx);
                }
                self.workspace.remove_pane(id);
            }
        }
        cx.notify();
    }

    /// What Close Tab (⌘W) closes in a checkout's tab: the Changes or Files panel while the
    /// person is in it; else, in a split, the pane the person is in, the others staying; alone,
    /// the tab.
    pub(super) fn close_current(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.in_panel() {
            self.close_right_panel(cx);
            return;
        }
        let Some(at) = self.workspace.shown_tab() else {
            return;
        };
        match self.workspace.tab(at) {
            Some(tab @ Tab::Split(_)) => {
                let id = tab.current().id;
                self.close_pane(id, window, cx);
            }
            Some(Tab::Single(_)) => self.close_tab_at(at, window, cx),
            None => {}
        }
    }

    /// Closes the tab at `at`, as `(project, branch, tab)`, asking first when its files have
    /// unsaved edits, its terminals run something, its chats are at work or its pages ask to
    /// confirm leaving. Its terminals end, and its chats stop.
    pub fn close_tab_at(
        &mut self,
        at: (usize, usize, usize),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(tab) = self.workspace.tab(at) else {
            return;
        };
        let ask = self.to_ask(&tab.panes(), window, cx);
        let id = tab.first().id;
        let close = move |shell: &mut Self, cx: &mut Context<Self>| {
            if let Some((at, _)) = shell.workspace.find_pane(|pane| pane.id == id) {
                shell.close_tab_now(at, cx);
            }
        };
        self.ask_then(ask, close, window, cx);
    }

    /// Ends the terminals of what's closing and does `close`, asking first about what's running
    /// in them, then about its chats at work, then about what's unsaved in its editors, then its
    /// pages whether the person may leave them: once it's agreed, saved or let go, and they may.
    /// With the keyboard in it, what shows in its place has the keyboard.
    pub(super) fn ask_then(
        &mut self,
        ToAsk { files, terminals, chats, pages, typing }: ToAsk,
        close: impl FnOnce(&mut Self, &mut Context<Self>) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let editors = (files.iter())
            .filter_map(|file| file.read(cx).unsaved().cloned())
            .collect();
        let asked = terminals.clone();
        let then = move |shell: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
            let close = move |shell: &mut Self, cx: &mut Context<Self>| {
                shell.end_terminals(&terminals, cx);
                close(shell, cx);
                if typing {
                    shell.keys_to_shown_tab(cx);
                }
            };
            let ask_files = move |shell: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
                shell.ask_about_files_and_pages_then(editors, pages, close, window, cx);
            };
            shell.ask_to_stop_chats(&chats, ask_files, window, cx);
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

    /// Does `close` once the unsaved edits in `editors` are saved or let go, and the person may
    /// leave `pages`, each asked about first.
    pub(super) fn ask_about_files_and_pages_then(
        &mut self,
        editors: Vec<Entity<FileEditor>>,
        pages: Vec<WeakEntity<BrowserView>>,
        close: impl FnOnce(&mut Self, &mut Context<Self>) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ask_pages = move |shell: &mut Self, cx: &mut Context<Self>| {
            shell.ask_pages_then(pages, close, cx);
        };
        self.ask_about_files_then(editors, ask_pages, window, cx);
    }

    /// Does `close` now when `editors` have no unsaved edits, and otherwise asks about them
    /// first: once they're saved or let go.
    fn ask_about_files_then(
        &mut self,
        editors: Vec<Entity<FileEditor>>,
        close: impl FnOnce(&mut Self, &mut Context<Self>) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if editors.is_empty() {
            return close(self, cx);
        }
        let shell = cx.entity().downgrade();
        let then = move |cx: &mut App| {
            (shell.update(cx, close)).ok();
        };
        files::ask(editors, then, window, cx);
    }

    /// Closes the tab at `at`, as `(project, branch, tab)`, whatever its files have, and
    /// the detached `DevTools` of its pages wherever they are, keeping it to open again.
    pub(crate) fn close_tab_now(&mut self, at: (usize, usize, usize), cx: &mut Context<Self>) {
        let (project, branch, _) = at;
        let Some(tab) = self.workspace.tab(at) else {
            return;
        };
        let panes: Vec<_> = tab
            .panes()
            .into_iter()
            .map(|pane| (pane.id, pane.view().cloned()))
            .collect();
        for view in panes.iter().filter_map(|(_, view)| view.clone()) {
            self.let_devtools_go(view, cx);
        }
        let unit = &self.workspace.projects[project].branches[branch];
        let from = ClosedFrom::Checkout(unit.worktree.path.clone());
        if let Some(now) = panes.iter().find_map(|(id, _)| unit.tab_with(*id))
            && let Some(tab) = self.workspace.close_tab(project, branch, now)
        {
            let closed = ClosedTab { from, at: now, tab };
            self.workspace.remember_closed(closed, cx);
        }
        cx.notify();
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
