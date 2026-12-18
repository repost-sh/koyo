//! A worktree's Editor as its pane shows it: the workbench's page once the server runs, a
//! word on where the server stands until then. Making the view is what asks for the server,
//! so a tab brought back with the window and never shown starts nothing. What the view is
//! asked to show goes to its workbench's companion extension (`service`), and waits for it
//! when the workbench hasn't loaded yet, which it then does out of sight. A remote worktree's
//! goes to its host, which does the same there (`remote`). Everything else an
//! editor does is the workbench's own: the view asks nothing more of it and hears nothing
//! back.

use std::path::Path;

use gpui_kit::{
    AnyElement, App, AppContext as _, ClickEvent, Context, Entity, EventEmitter, FocusHandle,
    Focusable, InteractiveElement as _, IntoElement, ParentElement as _, Render, Styled as _,
    Subscription, Task, Window, div,
};
use koyo_workspace_control::{ClientError, EditorShow};

use super::Opened;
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
    /// The worktree, whose folder the workbench opens.
    opened: Opened,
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
    /// The Editor of the worktree `opened` names. Its server starts for it unless it runs.
    pub fn new(opened: Opened, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let editors = Editors::global(cx);
        let focus = cx.focus_handle();
        let id = cx.entity_id();
        editors.update(cx, |editors, cx| match &opened {
            Opened::Here(folder) => editors.attach(folder, id, cx),
            Opened::On { .. } => editors.attach_remote(&opened, id, cx),
        });
        let (releasing, left) = (editors.clone(), opened.clone());
        cx.on_release(move |_, cx| {
            releasing.update(cx, |editors, cx| match &left {
                Opened::Here(folder) => editors.detach(folder, id, cx),
                Opened::On { seat, .. } => editors.detach_remote(seat, id),
            });
        })
        .detach();
        let subscriptions = vec![
            cx.observe_in(&editors, window, |this, _, window, cx| {
                this.follow_server(window, cx);
            }),
            cx.on_focus(&focus, Self::focus_page),
        ];
        let mut view = EditorView {
            opened,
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
        self.opened.folder()
    }

    /// The page the workbench is in, once there is one: what's asked before the pane closes
    /// whether the person may leave it, and what has the keyboard while the Editor does.
    pub fn page(&self) -> Option<&Entity<BrowserView>> {
        self.page.as_ref().map(|(_, page)| page)
    }

    /// Shows `show` in the workbench: at once when it's linked, else once it is. A workbench
    /// no pane draws works on it out of sight. Done once it's sent, or kept to send: a remote
    /// worktree's host may refuse it, as a file that isn't there.
    pub fn show(&mut self, show: Show, cx: &mut Context<Self>) -> Task<Result<(), ClientError>> {
        #[cfg(test)]
        self.asked.push(show.clone());
        let told = self.told(show);
        let sent = match &self.opened {
            Opened::Here(folder) => {
                let tell = match told {
                    EditorShow::File { path, line, column } => Tell::Open { path, line, column },
                    EditorShow::Changes => Tell::Changes {},
                };
                self.editors.update(cx, |editors, _| editors.tell(folder, tell));
                Task::ready(Ok(()))
            }
            Opened::On { .. } => {
                let opened = self.opened.clone();
                self.editors.update(cx, |editors, cx| editors.show_remote(&opened, told, cx))
            }
        };
        if let Some(page) = self.page().filter(|page| !page.read(cx).drawn()) {
            page.update(cx, BrowserView::work_out_of_sight);
        }
        sent
    }

    /// Everything it was asked to show, in order.
    #[cfg(test)]
    pub fn asked(&self) -> &[Show] {
        &self.asked
    }

    /// `show` as the workbench is told it, its files by their whole paths.
    fn told(&self, show: Show) -> EditorShow {
        match show {
            Show::File(Place { path, at }) => EditorShow::File {
                path: self.whole(&path),
                line: at.map(|at| at.line),
                column: at.and_then(|at| at.column),
            },
            Show::Changes => EditorShow::Changes,
        }
    }

    /// `path`, one in the worktree or a whole one, as the workbench names files.
    fn whole(&self, path: &Path) -> String {
        self.opened.folder().join(path).to_string_lossy().into_owned()
    }

    /// The server started, stopped or failed: the view has the workbench's page of the server
    /// that runs, made now if it's another start's or there was none, and no page otherwise.
    /// A page made while something waits to be shown loads out of sight.
    fn follow_server(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let status = self.status(cx);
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
        let queued = match &self.opened {
            Opened::Here(folder) => self.editors.read(cx).has_queued(folder),
            Opened::On { .. } => true,
        };
        if queued {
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

    /// Where the server of its worktree's Editor stands.
    fn status(&self, cx: &App) -> service::Status {
        let editors = self.editors.read(cx);
        match &self.opened {
            Opened::Here(folder) => editors.status(folder),
            Opened::On { seat, .. } => editors.remote_status(seat),
        }
    }

    /// What the pane says while it has no page: that the Editor starts, or waits for its
    /// container, or why it didn't, with a way to try again; or that its host can't be reached,
    /// which comes back by itself.
    fn notice(&self, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let (says, again) = match self.status(cx) {
            service::Status::Failed(why) => (Line::said(why), true),
            service::Status::Unreached(why) => (Line::said(why), false),
            service::Status::Waiting => {
                let waits = "The Editor starts once this worktree's container runs";
                (Line::marked(Mark::Working, waits), false)
            }
            service::Status::Starting | service::Status::Running { .. } => {
                (Line::marked(Mark::Working, "Starting the Editor"), false)
            }
        };
        let retry: toolbar::OnClick = Box::new(cx.listener(|this, _: &ClickEvent, _, cx| {
            let opened = this.opened.clone();
            this.editors.update(cx, |editors, cx| match &opened {
                Opened::Here(_) => editors.retry(cx),
                Opened::On { seat, .. } => editors.retry_remote(seat, cx),
            });
        }));
        let action = again.then_some(("editor-try-again", "Try Again", retry));
        toolbar::notice(p, &says, Vec::from_iter(action))
            .size_full()
            .into_any_element()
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
