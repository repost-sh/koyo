//! The views of the terminals (`docs/terminals.md` 7.1): made the first time a tab is drawn,
//! with responsive mode round each, drawn in its pane beside its activity, and heard as the
//! terminal opens, ends, or has a link opened; and each tab titled as its daemon says the
//! terminal is called.

use std::cell::Cell;
use std::path::Path;

use gpui_kit::{
    AnyElement, AppContext as _, Context, Entity, InteractiveElement as _, IntoElement as _,
    ParentElement as _, Styled as _, Window, div,
};
use koyo_term::{LinkTarget, Source, TerminalEvent, TerminalView};

use super::{Made, beside, responsive};
use crate::model::{Spot, TermRef};
use crate::settings;
use crate::shell::{Shared, Shell, heard_where_held};
use crate::theme::{self, Palette};

impl Shell {
    /// The view of `terminal`, made now if it hasn't been: attached to it, or running it again
    /// by its handle when it ended with the daemon it ran under (`restore.rs`), closed as
    /// Settings → Terminal says once it ends again.
    pub fn terminal_view(
        &mut self,
        terminal: &TermRef,
        cx: &mut Context<Self>,
    ) -> Option<Entity<TerminalView>> {
        let look = theme::terminal::look(cx);
        let made = (self.shared.read(cx).terminals.views.get(terminal))
            .map(|made| (made.view.clone(), made.look == look));
        match made {
            Some((view, true)) => return Some(view),
            Some((view, false)) => {
                self.shared.update(cx, |shared, _| {
                    if let Some(made) = shared.terminals.views.get_mut(terminal) {
                        made.look = look.clone();
                    }
                });
                view.update(cx, |view, cx| view.set_look(look, cx));
                return Some(view);
            }
            None => {}
        }
        let (source, client, roots) = self.shared.update(cx, |shared, cx| {
            let terminals = &shared.terminals;
            let handle = terminal.handle.clone();
            let source = if terminals.respawning.contains(terminal) {
                let close_after_exit = settings::get(cx).terminal_clean_up.close_after_exit();
                Source::Respawn(handle, close_after_exit)
            } else {
                Source::Existing { handle }
            };
            let client = terminals.client(&terminal.host)?;
            let roots = (shared.workspace.terminals_held())
                .find(|(_, held)| *held == terminal)
                .and_then(|(unit, _)| unit.local())
                .map(Path::to_path_buf);
            Some((source, client, roots))
        })?;
        let view = cx.new(|cx| {
            let mut view = TerminalView::new(client, source, look.clone(), cx);
            view.set_link_roots(roots.into_iter().collect());
            view
        });
        let held = terminal.clone();
        let events = heard_where_held(
            &self.shared,
            &view,
            move |shared: &Shared, _, _| {
                let ((project, branch, tab), _) = shared.workspace.pane_of_terminal(&held)?;
                Some(Spot::Checkout(project, branch, tab))
            },
            |this, _, event, window, cx| this.terminal_event(event, window, cx),
            cx,
        );
        let heard = terminal.clone();
        let said = self.shared.update(cx, |_, cx| {
            cx.subscribe(&view, move |shared, _, event, cx| {
                shared.terminal_said(&heard, event, cx);
            })
        });
        let responsive =
            cx.new(|cx| responsive::ResponsiveTerminal::new(terminal.clone(), view.clone(), cx));
        let made = Made {
            view: view.clone(),
            responsive,
            look,
            pinned: false,
            seen: Cell::new(true),
            _hearing: [said, events],
        };
        self.shared.update(cx, |shared, cx| {
            shared.terminals.views.insert(terminal.clone(), made);
            shared.terminals.tell_unreached(cx);
        });
        Some(view)
    }

    /// What `terminal`'s pane shows once its view is made: the view, beside its activity.
    pub(crate) fn terminal_pane(
        &self,
        terminal: &TermRef,
        p: Palette,
        cx: &Context<Self>,
    ) -> Option<AnyElement> {
        let view = (self.shared.read(cx))
            .terminals
            .views
            .get(terminal)?
            .responsive
            .clone();
        let view = self.beside_panel(terminal, view.into_any_element(), p, cx);
        let toggled = terminal.clone();
        let pane = div()
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .on_action(cx.listener(move |this, _: &beside::ToggleActivity, _, cx| {
                this.shared
                    .update(cx, |shared, cx| shared.toggle_activity(&toggled, cx));
            }))
            .child(div().flex_1().min_h_0().child(view))
            .children(self.shared.read(cx).terminal_held(terminal))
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
            TerminalEvent::Opened(_)
            | TerminalEvent::Closed
            | TerminalEvent::ReplaceDaemon
            | TerminalEvent::Responsive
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
    /// What `terminal`'s view says of it, heard once for the app whichever window holds its tab:
    /// it opened, closed, its daemon is to be replaced, or its pin changed. A link ⌘-clicked is
    /// the window's (`Shell::terminal_event`).
    fn terminal_said(&mut self, terminal: &TermRef, event: &TerminalEvent, cx: &mut Context<Self>) {
        match event {
            TerminalEvent::Opened(record) => {
                self.terminals.of_mut(terminal.host).states.upsert(record);
                self.terminals.respawning.remove(terminal);
                if !self.terminals.draws_chat(terminal.host, &record.handle) {
                    self.retitle_tab(terminal, cx);
                }
            }
            TerminalEvent::Closed => self.terminal_closed(terminal, cx),
            TerminalEvent::ReplaceDaemon => self.replace_daemon(cx),
            TerminalEvent::Responsive => {
                if let Some(made) = self.terminals.views.get_mut(terminal) {
                    let pinned = made.view.read(cx).pinned().is_some();
                    if made.pinned != pinned {
                        made.pinned = pinned;
                        cx.notify();
                    }
                }
            }
            TerminalEvent::OpenLink(_)
            | TerminalEvent::Exited(_)
            | TerminalEvent::PinRefused(..)
            | TerminalEvent::Behind(_) => {}
        }
    }

    /// Calls `terminal`'s tab what its daemon says the terminal is called (`terminal_title`), once
    /// it has said: the title its program set, else what it runs, a chat's without the mark its
    /// CLI leads it with. The one place a terminal's tab is titled again.
    pub(super) fn retitle_tab(&mut self, terminal: &TermRef, cx: &mut Context<Self>) {
        if self.terminals.state(&terminal.host, &terminal.handle).is_none()
        {
            return;
        }
        let title = self.terminal_title(terminal);
        if self.workspace.retitle_terminal(terminal, title) {
            cx.notify();
        }
    }
}
