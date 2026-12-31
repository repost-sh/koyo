//! The chat panes' views (`docs/chat.md` 5.2): made as their tab is first shown, of the thread
//! each pane shows on the host of the tab's checkout, told where their chats work once the
//! window's checkout is held and which host their worktree is under way to, and heard as a chat
//! is made, changes its provider, opens a file or runs a script.

use std::cell::Cell;

use gpui_kit::{AppContext as _, Context, SharedString, Window};
use koyo_workspace_control::MoveState;

use super::Made;
use crate::chat::view::details::Workplace;
use crate::chat::view::{ChatView, ChatViewEvent};
use crate::editor::Place;
use crate::hosts::Hosts;
use crate::model::ChatPane;
use crate::place::{Seat, WorktreeId};
use crate::shell::moves::named;
use crate::shell::{Shared, Shell, heard_where_held};

impl Shell {
    /// Makes the views the shown tab's chat panes in `missing` lack, each of the thread its pane
    /// shows on the host of the tab's checkout, so the panes draw them (`Shell::make_shown`), and
    /// tells the tab's chats where they work.
    pub(crate) fn make_chats(
        &mut self,
        missing: Vec<(u64, ChatPane)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(unit) = self.shared.read(cx).workspace.branch(self.win) else {
            return;
        };
        let at = (unit.seat(), unit.id.clone());
        if !missing.is_empty() {
            let project = (self.shared.read(cx).workspace)
                .project(self.win)
                .map(|project| project.name.clone());
            let place: SharedString = match project {
                Some(project) => format!("{project} / {}", unit.name()).into(),
                None => unit.name(),
            };
            for (pane, chat) in missing {
                self.make_chat_view(pane, chat, &at, place.clone(), window, cx);
            }
        }
        self.tell_chats_where_they_work(cx);
        self.tell_chats_of_move(cx);
    }

    /// Tells the shown tab's chats the host their worktree is under way to, while it is, which a
    /// chat the move holds says (`docs/hosts.md` 6.3).
    fn tell_chats_of_move(&mut self, cx: &mut Context<Self>) {
        let shared = self.shared.read(cx);
        let Some(unit) = shared.workspace.branch(self.win) else {
            return;
        };
        let to: Option<SharedString> = (unit.moving.as_ref())
            .filter(|moving| matches!(moving.state, MoveState::Moving { .. }))
            .map(|moving| named(&Hosts::global(cx).id_of(moving.to), cx).within.into());
        let Some(tab) = unit.shown_tab(self.win) else {
            return;
        };
        let told: Vec<u64> = (tab.chat_panes())
            .map(|(pane, _)| pane)
            .filter(|pane| {
                let made = shared.chat_tabs.views.get(pane);
                made.is_some_and(|made| made.moving != to)
            })
            .collect();
        if told.is_empty() {
            return;
        }
        self.shared.update(cx, |shared, cx| {
            for pane in told {
                let Some(made) = shared.chat_tabs.views.get_mut(&pane) else {
                    continue;
                };
                made.moving.clone_from(&to);
                let (composer, to) = (made.view.read(cx).composer.clone(), to.clone());
                composer.update(cx, |composer, cx| composer.set_moving(to, cx));
            }
        });
    }

    /// Tells the shown tab's chats where they work, once the window's checkout is held, which it
    /// is of this machine's alone.
    fn tell_chats_where_they_work(&mut self, cx: &mut Context<Self>) {
        let shared = self.shared.read(cx);
        let (Some(project), Some(unit)) = (
            shared.workspace.project(self.win),
            shared.workspace.branch(self.win),
        ) else {
            return;
        };
        let Some(folder) = unit.local() else {
            return;
        };
        let held = shared.checkouts.selected_at(self.win, folder);
        let (Some(checkout), Some(tab)) = (held, unit.shown_tab(self.win)) else {
            return;
        };
        let place = Workplace {
            branch: unit.name(),
            folder: folder.to_owned(),
            project: project.key.clone(),
            is_main: unit.is_main(),
            checkout: checkout.clone(),
        };
        let moved: Vec<u64> = (tab.chat_panes())
            .map(|(pane, _)| pane)
            .filter(|pane| {
                let made = shared.chat_tabs.views.get(pane);
                made.is_some_and(|made| made.place.as_ref() != Some(&place))
            })
            .collect();
        if moved.is_empty() {
            return;
        }
        self.shared.update(cx, |shared, cx| {
            for pane in moved {
                let Some(made) = shared.chat_tabs.views.get_mut(&pane) else {
                    continue;
                };
                made.place = Some(place.clone());
                let place = place.clone();
                made.view.update(cx, |view, cx| view.set_place(place, cx));
            }
        });
    }

    fn make_chat_view(
        &mut self,
        pane: u64,
        chat: ChatPane,
        (seat, worktree): &(Seat, WorktreeId),
        place: SharedString,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(chats) = self.shared.read(cx).chat_tabs.of(&seat.host).cloned() else {
            return;
        };
        let at = (worktree.clone(), seat.path.clone());
        let (thread, provider) = (chat.thread, chat.provider);
        let view = cx.new(|cx| ChatView::new(chats, at, place, thread, provider, window, cx));
        let events = heard_where_held(
            &self.shared,
            &view,
            move |shared: &Shared, _, _| shared.workspace.spot_of(pane),
            |this, _, event, window, cx| this.chat_event(event, window, cx),
            cx,
        );
        let said = self.shared.update(cx, |_, cx| {
            cx.subscribe(&view, move |shared, _, event, cx| {
                shared.chat_said(pane, event, cx);
            })
        });
        let next = (self.shared).update(cx, |shared, _| {
            shared.chat_tabs.say_next.take_if(|(next, _)| *next == pane)
        });
        if let Some((_, text)) = next {
            let composer = view.read(cx).composer.clone();
            cx.defer_in(window, move |_, window, cx| {
                composer.update(cx, |composer, cx| composer.say(&text, window, cx));
            });
        }
        let (header, card) = (view.read(cx).header(), view.read(cx).card());
        let made = Made {
            view,
            header,
            card,
            seat: seat.clone(),
            place: None,
            seen: Cell::new(true),
            moving: None,
            _hearing: [said, events],
        };
        self.shared.update(cx, |shared, _| {
            shared.chat_tabs.views.insert(pane, made);
        });
    }
}

impl Shell {
    /// What a chat pane's view says that's the window's to act on: a file it names opens in a tab
    /// here, a script runs in a terminal here. What it says of the chat itself is the app's
    /// (`Shared::chat_said`).
    fn chat_event(&mut self, event: &ChatViewEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            ChatViewEvent::OpenFile(path) => {
                self.open_file(Place::file(path.clone()), true, window, cx);
            }
            ChatViewEvent::RunScript { script, folder } => {
                self.run_script(folder.clone(), script, cx);
            }
            ChatViewEvent::Created(_)
            | ChatViewEvent::Forked { .. }
            | ChatViewEvent::ProviderChanged(_) => {}
        }
    }
}

impl Shared {
    /// What chat pane `pane`'s view says of its chat, heard once for the app whichever window
    /// holds its tab: the chat was made, or moved to another provider. What it asks of a window is
    /// that window's (`Shell::chat_event`).
    fn chat_said(&mut self, pane: u64, event: &ChatViewEvent, cx: &mut Context<Self>) {
        match event {
            ChatViewEvent::Created(id) => self.chat_created(pane, id, cx),
            ChatViewEvent::Forked { id, cwd, provider } => {
                if let Some(host) = self.workspace.host_of_pane(pane) {
                    let seat = Seat {
                        host,
                        path: cwd.clone(),
                    };
                    let _ = self.add_chat(&seat, id.clone(), provider, true, cx);
                    if let Some(chats) = self.chat_tabs.of(&host).cloned() {
                        chats.update(cx, |chats, cx| chats.placed(id, cx));
                    }
                }
            }
            ChatViewEvent::ProviderChanged(provider) => {
                if self.workspace.set_chat_provider(pane, provider) {
                    cx.notify();
                }
            }
            ChatViewEvent::OpenFile(_) | ChatViewEvent::RunScript { .. } => {}
        }
    }
}
