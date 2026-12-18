//! The views of the terminal tabs (`docs/terminals.md` 7.1): made the first time a tab is
//! drawn, with responsive mode round each, drawn in its pane beside its activity, and heard as
//! the terminal says what it's called, ends, or has a link opened.

use std::cell::Cell;
use std::path::Path;

use gpui_kit::{
    AnyElement, AppContext as _, Context, Entity, InteractiveElement as _, IntoElement as _,
    ParentElement as _, Styled as _, Window, div,
};
use koyo_term::{LinkTarget, Source, TerminalEvent, TerminalView};
use koyo_term_control::CliChat;

use super::{Made, Shown, beside, responsive};
use crate::cli_chat;
use crate::model::Spot;
use crate::shell::{Shared, Shell, heard_where_held};
use crate::theme::{self, Palette};

impl Shell {
    /// The view for terminal tab `id`, made now if it hasn't been.
    pub fn terminal_view(
        &mut self,
        id: u64,
        cx: &mut Context<Self>,
    ) -> Option<Entity<TerminalView>> {
        let look = theme::terminal::look(cx);
        let made = (self.shared.read(cx).terminals.views.get(&id))
            .map(|made| (made.view.clone(), made.look == look));
        match made {
            Some((view, true)) => return Some(view),
            Some((view, false)) => {
                self.shared.update(cx, |shared, _| {
                    if let Some(made) = shared.terminals.views.get_mut(&id) {
                        made.look = look.clone();
                    }
                });
                view.update(cx, |view, cx| view.set_look(look, cx));
                return Some(view);
            }
            None => {}
        }
        let (Shown { host, source }, client, roots) = self.shared.update(cx, |shared, cx| {
            let shown = if let Some(shown) = shared.terminals.sources.get(&id) {
                shown.clone()
            } else {
                let shown = shared.chat_source(id, cx)?;
                shared.terminals.sources.insert(id, shown.clone());
                shown
            };
            let client = shared.terminals.client(&shown.host)?;
            let roots = (shared.workspace.terminal_tabs())
                .find(|(_, tab)| *tab == id)
                .and_then(|(unit, _)| unit.local())
                .map(Path::to_path_buf);
            Some((shown, client, roots))
        })?;
        let view = cx.new(|cx| {
            let mut view = TerminalView::new(client, source, look.clone(), cx);
            view.set_link_roots(roots.into_iter().collect());
            view
        });
        let events = heard_where_held(
            &self.shared,
            &view,
            move |shared: &Shared, _, _| {
                let found = shared
                    .workspace
                    .find_pane(|pane| pane.terminal() == Some(id));
                found.map(|((project, branch, tab), _)| Spot::Checkout(project, branch, tab))
            },
            |this, _, event, window, cx| this.terminal_event(event, window, cx),
            cx,
        );
        let said = self.shared.update(cx, |_, cx| {
            cx.subscribe(&view, move |shared, _, event, cx| {
                shared.terminal_said(id, event, cx);
            })
        });
        let responsive = cx.new(|cx| responsive::ResponsiveTerminal::new(id, view.clone(), cx));
        let made = Made {
            host,
            view: view.clone(),
            responsive,
            look,
            pinned: false,
            seen: Cell::new(true),
            _hearing: [said, events],
        };
        self.shared.update(cx, |shared, cx| {
            shared.terminals.views.insert(id, made);
            shared.terminals.tell_unreached(cx);
        });
        Some(view)
    }

    /// What terminal `id`'s pane shows once its view is made: the view, beside its activity.
    pub(crate) fn terminal_pane(
        &self,
        id: u64,
        p: Palette,
        cx: &Context<Self>,
    ) -> Option<AnyElement> {
        let view = (self.shared.read(cx))
            .terminals
            .views
            .get(&id)?
            .responsive
            .clone();
        let view = self.beside_panel(id, view.into_any_element(), p, cx);
        let pane = div()
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .on_action(cx.listener(move |this, _: &beside::ToggleActivity, _, cx| {
                this.shared
                    .update(cx, |shared, cx| shared.toggle_activity(id, cx));
            }))
            .child(div().flex_1().min_h_0().child(view))
            .children(self.shared.read(cx).terminal_held(id))
            .into_any_element();
        Some(pane)
    }

    /// What a terminal tab's view says that's the window's to act on: a link ⌘-clicked opens in
    /// it. What it says of the terminal itself is the app's (`Shared::terminal_said`).
    fn terminal_event(
        &mut self,
        event: &TerminalEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            TerminalEvent::OpenLink(target) => self.open_link(target, window, cx),
            TerminalEvent::Title(_)
            | TerminalEvent::Opened(_)
            | TerminalEvent::Closed
            | TerminalEvent::ReplaceDaemon
            | TerminalEvent::Responsive
            | TerminalEvent::Bell
            | TerminalEvent::Exited(_)
            | TerminalEvent::PinRefused(..)
            | TerminalEvent::Behind(_) => {}
        }
    }

    /// Opens what a link ⌘-clicked in a terminal names: a file, at its line and column when
    /// the link gives them (`Shell::open_file`), or a page in the browser.
    fn open_link(&mut self, target: &LinkTarget, window: &mut Window, cx: &mut Context<Self>) {
        match target {
            LinkTarget::File { path, line, column } => {
                let place = crate::editor::Place {
                    path: path.clone(),
                    at: line.map(|line| crate::editor::At {
                        line,
                        column: *column,
                    }),
                };
                self.open_file(place, true, window, cx);
            }
            LinkTarget::Url(url) => cx.open_url(url),
        }
    }
}

impl Shared {
    /// What terminal tab `id`'s view says of the terminal, heard once for the app whichever
    /// window holds its tab: it opened, closed or was renamed, its daemon is to be replaced, or its
    /// pin changed. A link ⌘-clicked is the window's (`Shell::terminal_event`).
    fn terminal_said(&mut self, id: u64, event: &TerminalEvent, cx: &mut Context<Self>) {
        let title = match event {
            TerminalEvent::Title(title) if !title.is_empty() => title.clone(),
            TerminalEvent::Opened(record) => {
                let Some(host) = self.terminals.host_of(id) else {
                    return;
                };
                self.terminals.of_mut(host).states.upsert(record);
                let name = record.name.clone();
                let source = Source::Existing {
                    handle: record.handle.clone(),
                    name: name.clone(),
                    name_from: record.name_from,
                };
                self.terminals.sources.insert(id, Shown { host, source });
                self.type_waiting(cx);
                if self.terminals.draws_chat(host, &record.handle) {
                    return;
                }
                name
            }
            TerminalEvent::Closed => {
                self.terminal_closed(id, cx);
                return;
            }
            TerminalEvent::ReplaceDaemon => {
                self.replace_daemon(cx);
                return;
            }
            TerminalEvent::Responsive => {
                if let Some(made) = self.terminals.views.get_mut(&id) {
                    let pinned = made.view.read(cx).pinned().is_some();
                    if made.pinned != pinned {
                        made.pinned = pinned;
                        cx.notify();
                    }
                }
                return;
            }
            TerminalEvent::Title(_)
            | TerminalEvent::OpenLink(_)
            | TerminalEvent::Bell
            | TerminalEvent::Exited(_)
            | TerminalEvent::PinRefused(..)
            | TerminalEvent::Behind(_) => return,
        };
        let chats = self.chats().clone();
        {
            let named = |chat: Option<&CliChat>| {
                let marked = chat
                    .and_then(|chat| {
                        chats
                            .read(cx)
                            .provider_status(&chat.provider, cx)?
                            .cli
                            .as_ref()
                    })
                    .is_some_and(|cli| cli.marks_title);
                let title = if marked {
                    cli_chat::unmarked(&title)
                } else {
                    &title
                };
                title.to_owned().into()
            };
            if self.workspace.retitle_terminal(id, named) {
                cx.notify();
            }
        }
    }
}
