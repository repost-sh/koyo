//! A worktree's Editor as its pane shows it: the workbench's page once the server runs, a
//! word on where the server stands until then. Making the view is what asks for the server,
//! so a tab brought back with the window and never shown starts nothing. What the view is
//! asked to show goes to its workbench's companion extension (`service`), and waits for it
//! when the workbench hasn't loaded yet, which it then does out of sight. Everything else an
//! editor does is the workbench's own: the view asks nothing more of it and hears nothing
//! back.

use std::path::{Path, PathBuf};

use gpui_kit::{
    AnyElement, App, AppContext as _, ClickEvent, Context, Entity, EventEmitter, FocusHandle,
    Focusable, InteractiveElement as _, IntoElement, ParentElement as _, Render, Styled as _,
    Subscription, Window, div,
};
use super::service::{self, Editors};
use koyo_daemon::editor::wire::Tell;
use crate::browser::{self, BrowserEvent, BrowserView, toolbar};
use crate::checklist::{Line, Mark};
use crate::editor::{Place, Show, WORKBENCH};
use crate::theme::{self, Palette};

/// What an Editor asks of the shell.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EditorEvent {
    /// The workbench opened a link: a page for a tab of the person's, beside the Editor's.
    OpenPage(String),
    /// The workbench asks the person closing it to confirm leaving.
    AsksToLeave,
}

pub struct EditorView {
    /// The worktree's folder, which the workbench opens.
    folder: PathBuf,
    focus: FocusHandle,
    editors: Entity<Editors>,
    /// The workbench's page, and the start of the server it was made on: a server started
    /// again serves another page.
    page: Option<(u64, Entity<BrowserView>)>,
    _page_events: Option<Subscription>,
    _subscriptions: Vec<Subscription>,
    /// Everything it was asked to show, in order, for tests to read.
    #[cfg(test)]
    asked: Vec<Show>,
}

impl EventEmitter<EditorEvent> for EditorView {}

impl Focusable for EditorView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl EditorView {
    /// The Editor of the worktree at `folder`. The server starts for it unless it runs.
    pub fn new(folder: PathBuf, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let editors = Editors::global(cx);
        let focus = cx.focus_handle();
        let id = cx.entity_id();
        editors.update(cx, |editors, cx| editors.attach(&folder, id, cx));
        let (releasing, left) = (editors.clone(), folder.clone());
        cx.on_release(move |_, cx| {
            releasing.update(cx, |editors, cx| editors.detach(&left, id, cx));
        })
        .detach();
        let subscriptions = vec![
            cx.observe_in(&editors, window, |this, _, window, cx| this.follow_server(window, cx)),
            cx.on_focus(&focus, window, Self::focus_page),
        ];
        let mut view = EditorView {
            folder,
            focus,
            editors,
            page: None,
            _page_events: None,
            _subscriptions: subscriptions,
            #[cfg(test)]
            asked: Vec::new(),
        };
        view.follow_server(window, cx);
        view
    }

    /// The worktree's folder.
    #[cfg(test)]
    pub fn folder(&self) -> &Path {
        &self.folder
    }

    /// The page the workbench is in, once there is one: what's asked before the pane closes
    /// whether the person may leave it, and what has the keyboard while the Editor does.
    pub fn page(&self) -> Option<&Entity<BrowserView>> {
        self.page.as_ref().map(|(_, page)| page)
    }

    /// Shows `show` in the workbench: at once when it's linked, else once it is. A workbench
    /// no pane draws works on it out of sight.
    pub fn show(&mut self, show: Show, cx: &mut Context<Self>) {
        #[cfg(test)]
        self.asked.push(show.clone());
        let tell = self.told(show);
        self.tell(tell, cx);
        if let Some(page) = self.page().filter(|page| !page.read(cx).drawn()) {
            page.update(cx, BrowserView::work_out_of_sight);
        }
    }

    /// Everything it was asked to show, in order.
    #[cfg(test)]
    pub fn asked(&self) -> &[Show] {
        &self.asked
    }

    fn tell(&self, tell: Tell, cx: &mut Context<Self>) {
        let folder = &self.folder;
        self.editors.update(cx, |editors, _| editors.tell(folder, tell));
    }

    /// `show` as the workbench is told it, its files by their whole paths.
    fn told(&self, show: Show) -> Tell {
        match show {
            Show::File(Place { path, at }) => Tell::Open {
                path: self.whole(&path),
                line: at.map(|at| at.line),
                column: at.and_then(|at| at.column),
            },
            Show::Changes => Tell::Changes {},
        }
    }

    /// `path`, one in the worktree or a whole one, as the workbench names files.
    fn whole(&self, path: &Path) -> String {
        self.folder.join(path).to_string_lossy().into_owned()
    }

    /// The server started, stopped or failed: the view has the workbench's page of the server
    /// that runs, made now if it's another start's or there was none, and no page otherwise.
    /// A page made while something waits to be shown loads out of sight.
    fn follow_server(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let status = self.editors.read(cx).status(&self.folder);
        let service::Status::Running { start, workbench } = status else {
            self.page = None;
            self._page_events = None;
            cx.notify();
            return;
        };
        if self.page.as_ref().is_some_and(|(of, _)| *of == start) {
            return;
        }
        let page = cx.new(|cx| BrowserView::editor(workbench, window, cx));
        self._page_events = Some(cx.subscribe(&page, Self::page_event));
        if self.editors.read(cx).has_queued(&self.folder) {
            page.update(cx, BrowserView::work_out_of_sight);
        }
        if self.focus.is_focused(window) {
            window.focus(&page.focus_handle(cx), cx);
        }
        self.page = Some((start, page));
        cx.notify();
    }

    /// The keyboard came to the Editor: it's the workbench's, once there is one.
    fn focus_page(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(page) = self.page() {
            window.focus(&page.focus_handle(cx), cx);
        }
    }

    /// What the workbench's page asks that the shell answers: a link it opens goes to a tab
    /// of the person's, in their profile, not to a page of the Editor's own; a page the
    /// engine made for it already is closed.
    fn page_event(&mut self, _: Entity<BrowserView>, event: &BrowserEvent, cx: &mut Context<Self>) {
        match event {
            BrowserEvent::OpenTab(url) | BrowserEvent::GoToTab(url) => {
                cx.emit(EditorEvent::OpenPage(url.clone()));
            }
            BrowserEvent::Adopted { pane, url, .. } => {
                browser::close_page(*pane, cx);
                cx.emit(EditorEvent::OpenPage(url.clone()));
            }
            BrowserEvent::AsksToLeave => cx.emit(EditorEvent::AsksToLeave),
            BrowserEvent::Changed
            | BrowserEvent::Detach(_)
            | BrowserEvent::Undock(_)
            | BrowserEvent::Closed
            | BrowserEvent::Activate
            | BrowserEvent::ClosedItself
            | BrowserEvent::Searched(_)
            | BrowserEvent::Visited(_)
            | BrowserEvent::SessionChanged => {}
        }
    }

    /// What the pane says while it has no page: that the Editor starts, or why it didn't,
    /// with a way to try again.
    fn notice(&self, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let failed = match self.editors.read(cx).status(&self.folder) {
            service::Status::Failed(why) => Some(why),
            service::Status::Starting | service::Status::Running { .. } => None,
        };
        let again: toolbar::OnClick = Box::new(cx.listener(|this, _: &ClickEvent, _, cx| {
            this.editors.update(cx, Editors::retry);
        }));
        let action = failed.is_some().then_some(("editor-try-again", "Try Again", again));
        let says = failed.map_or_else(|| Line::marked(Mark::Working, "Starting the Editor"), Line::said);
        toolbar::notice(p, &says, action).size_full().into_any_element()
    }
}

impl Render for EditorView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = theme::palette(cx);
        let shown = match self.page() {
            Some(page) => page.clone().into_any_element(),
            None => self.notice(p, cx),
        };
        div()
            .id("editor")
            .key_context(WORKBENCH)
            .track_focus(&self.focus)
            .size_full()
            .bg(p.floating())
            .child(shown)
    }
}
