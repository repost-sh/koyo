//! The Editor's pane on a checkout, one at most (`crate::editor`), and what the shell shows in
//! it: ⌘⇧E shows the Editor as it is, and View › Changes what changed, in its Source Control.
//! Asked for by the person in a chat or a terminal, by a link in it or a key, the Editor is
//! beside that pane, at its right in its tab; asked for anywhere else, or from a chat details
//! card's changes row, it's in a tab of its own, and an agent's tool names where its tab is:
//! each a [`Place`] (`one_tab`).

use gpui_kit::{
    App, AppContext as _, Context, Div, Entity, Focusable as _, InteractiveElement as _, Task,
    Window,
};

use super::one_tab::Place;
use super::{Shared, Shell, heard_where_held};
use crate::browser::profiles::By;
use koyo_workspace_control::ClientError;

use crate::browser::{EditorEvent, EditorView, Opened};
use crate::editor::{Show, ShowChanges, ShowChangesInTab, ShowEditor};
use crate::model::{Content, Pane, PaneKind, Tab, Win};

/// Whether the Editor the person asks for in `pane` opens beside it: a chat's, a terminal's or
/// a terminal group's pane.
pub(super) fn opens_beside(pane: &Pane) -> bool {
    matches!(
        pane.content,
        Content::Chat(_) | Content::CliChat(_) | Content::Terminal(_) | Content::TerminalGroup(_)
    )
}

impl Shell {
    /// What the window does with the Editor's actions wherever the keyboard is: ⌘⇧E shows the
    /// selected checkout's Editor, and View › Changes has it show what changed, where the person
    /// asks for it; a chat details card's changes row has it show what changed in a tab of its
    /// own. Either way it takes the keyboard.
    pub(super) fn handle_editor(root: Div, cx: &mut Context<Self>) -> Div {
        root.on_action(cx.listener(|this, _: &ShowEditor, window, cx| {
            this.show_editor(window, cx);
        }))
        .on_action(cx.listener(|this, _: &ShowChanges, window, cx| {
            this.edit(Show::Changes, true, window, cx);
        }))
        .on_action(cx.listener(|this, _: &ShowChangesInTab, window, cx| {
            this.edit_at(Some(Show::Changes), Place::Shown, true, window, cx);
        }))
    }

    /// Where the Editor the person asks for is: beside the chat or the terminal they're in,
    /// on the selected checkout's tab shown; with the person anywhere else, shown where it is,
    /// a new one in a tab of its own.
    pub(crate) fn place_asked(&self, cx: &App) -> Place {
        let (workspace, by) = (&self.shared.read(cx).workspace, self.win);
        let tab = workspace
            .tab_shown(by)
            .filter(|_| workspace.checkout_shown(by));
        let beside = tab.map(Tab::current).filter(|pane| opens_beside(pane));
        beside.map_or(Place::Shown, |pane| Place::Beside(pane.id))
    }

    /// Shows the selected checkout's Editor as it is, where the person asks for it
    /// ([`Self::place_asked`]), with the keyboard. `None` with no checkout selected.
    pub(crate) fn show_editor(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<u64> {
        self.edit_at(None, self.place_asked(cx), true, window, cx)
    }

    /// Shows `show` in the selected checkout's Editor, where the person asks for it
    /// ([`Self::place_asked`]); with `focus` it takes the keyboard. `None` with no checkout
    /// selected.
    pub fn edit(
        &mut self,
        show: Show,
        focus: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<u64> {
        self.edit_at(Some(show), self.place_asked(cx), focus, window, cx)
    }

    /// The Editor of the checkout `place` names, at `place`, with `show` shown in it if
    /// anything is asked of it; with `focus` the person is in its pane and it takes the
    /// keyboard. Its pane; `None` with no checkout to open it on. A show a remote worktree's host
    /// refuses is logged.
    pub(crate) fn edit_at(
        &mut self,
        show: Option<Show>,
        place: Place,
        focus: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<u64> {
        let (pane, shown) = self.edit_showing(show, place, focus, window, cx)?;
        cx.spawn(async move |_, _| {
            if let Err(why) = shown.await {
                log::warn!("the Editor didn't show what it was asked: {why}");
            }
        })
        .detach();
        Some(pane)
    }

    /// [`Self::edit_at`], with what showing `show` came to: done once it's sent or kept to
    /// send, or why a remote worktree's host refused it.
    pub(crate) fn edit_showing(
        &mut self,
        show: Option<Show>,
        place: Place,
        focus: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<(u64, Task<Result<(), ClientError>>)> {
        let pane = self.editor_pane_at(place, cx)?;
        let view = self.editor_view(pane, window, cx)?;
        let shown = match show {
            Some(show) => view.update(cx, |view, cx| view.show(show, cx)),
            None => Task::ready(Ok(())),
        };
        if focus {
            self.enter_pane(pane, cx);
            window.focus(&view.focus_handle(cx), cx);
        }
        cx.notify();
        Some((pane, shown))
    }

    /// The Editor's pane on the checkout `place` names, in this window: the one it has, shown
    /// where `place` says; or a new one there. `None` with no checkout to open it on.
    pub(crate) fn editor_pane_at(&mut self, place: Place, cx: &mut Context<Self>) -> Option<u64> {
        let by = self.win;
        (self.shared).update(cx, |shared, cx| shared.editor_pane_at(by, place, cx))
    }

    /// The view of the Editor pane `id`, made now in this window if it has none yet: a pane out
    /// of sight has none until something is shown in it. What it asks is heard by the window
    /// holding its pane, wherever that goes (`routed.rs`).
    pub(crate) fn editor_view(
        &mut self,
        id: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Entity<EditorView>> {
        let opened = {
            let workspace = &self.shared.read(cx).workspace;
            let ((project, branch, _), _) = workspace.find_pane(|pane| pane.id == id)?;
            let unit = workspace.unit(project, branch)?;
            match &unit.pane(id)?.content {
                Content::Editor(Some(view)) => return Some(view.clone()),
                Content::Editor(None) => match unit.local() {
                    Some(folder) => Opened::Here(folder.to_owned()),
                    None => Opened::On {
                        seat: unit.seat(),
                        project: (workspace.projects[project].part(&unit.host)?.seat.path).clone(),
                        worktree: unit.id.clone(),
                    },
                },
                _ => return None,
            }
        };
        let made = cx.new(|cx| EditorView::new(opened, window, cx));
        self.shared.update(cx, |shared, _| {
            if let Some(pane) = shared.workspace.pane_mut(id)
                && let Content::Editor(view) = &mut pane.content
            {
                *view = Some(made.clone());
            }
        });
        let holding = |shared: &Shared, view: &Entity<EditorView>, _: &App| {
            let located = shared.workspace.locate(|pane| pane.editor() == Some(view));
            located.map(|located| located.spot)
        };
        heard_where_held(&self.shared, &made, holding, Self::editor_event, cx).detach();
        Some(made)
    }

    /// What an Editor asks of the shell: a link its workbench opens gets a tab of the
    /// person's right after the Editor's, as a page's does (`open_after`), and shown; a
    /// workbench that asks the person closing it to confirm leaving is shown.
    fn editor_event(
        &mut self,
        view: &Entity<EditorView>,
        event: &EditorEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            EditorEvent::OpenPage(url) => {
                let workspace = &self.shared.read(cx).workspace;
                let located = workspace.locate(|pane| pane.editor() == Some(view));
                let opened = located.and_then(|located| {
                    self.open_after(located, None, url.clone(), By::Person, window, cx)
                });
                if let Some(id) =
                    opened.and_then(|opened| self.shared.read(cx).pane_showing(&opened))
                {
                    self.show_tab_holding(id, cx);
                }
            }
            EditorEvent::AsksToLeave => {
                let workspace = &self.shared.read(cx).workspace;
                let asks = workspace.find_pane(|pane| pane.editor() == Some(view));
                if let Some((_, pane)) = asks {
                    window.activate_window();
                    self.show_tab_holding(pane, cx);
                }
            }
        }
    }
}

impl Shared {
    /// The Editor's pane on the checkout `place` names, as window `by` asks for it: the one it
    /// has, shown where `place` says; or a new one there. `None` with no checkout to open it on.
    pub(crate) fn editor_pane_at(
        &mut self,
        by: Win,
        place: Place,
        cx: &mut Context<Self>,
    ) -> Option<u64> {
        let (project, branch) = match place {
            Place::Shown | Place::Beside(_) => self.workspace.selected_checkout(by)?,
            Place::After(after) => after?.0,
        };
        let unit = self.workspace.unit(project, branch)?;
        let open = (unit.tabs().iter().enumerate()).find_map(|(tab, panes)| {
            let pane = (panes.panes().into_iter()).find(|pane| pane.kind() == PaneKind::Editor)?;
            Some(((project, branch, tab), pane.id))
        });
        let make = |_: &mut Self, _: &mut Context<Self>| Pane::of(Content::Editor(None));
        self.one_pane(by, open, place, make, cx)
    }
}

#[cfg(test)]
mod tests;
