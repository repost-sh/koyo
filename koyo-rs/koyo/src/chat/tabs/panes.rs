//! The shell's side of chat tabs: a pane's view made of its host's chats, a chat opened on its
//! host's checkout, and the panes following what each host says of its chats' tabs.

use std::cell::Cell;
use std::collections::HashSet;
use std::path::PathBuf;

use gpui_kit::{
    Action, App, AppContext as _, Context, Entity, Focusable as _, SharedString, Window,
};
use koyo_agent::protocol::ids::ThreadId;
use koyo_agent::protocol::methods::ProviderStatus;
use koyo_workspace_control::MoveState;

use super::super::view::details::Workplace;
use super::super::view::{ChatView, ChatViewEvent};
use super::super::Chats;
use super::{ChatTabs, Made, RECENT_CHATS};
use crate::files::Place;
use crate::hosts::Hosts;
use crate::model::{ChatPane, chat_title};
use crate::place::{HostId, Seat, WorktreeId};
use crate::shell::Shell;
use crate::shell::moves::named;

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
        let Some(unit) = self.workspace.branch() else {
            return;
        };
        let at = (unit.seat(), unit.id.clone());
        if !missing.is_empty() {
            let project = self.workspace.project().map(|project| project.name.clone());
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
        let Some(unit) = self.workspace.branch() else {
            return;
        };
        let to: Option<SharedString> = (unit.moving.as_ref())
            .filter(|moving| matches!(moving.state, MoveState::Moving { .. }))
            .map(|moving| named(&Hosts::global(cx).id_of(moving.to), cx).within.into());
        let Some(tab) = unit.shown_tab() else {
            return;
        };
        for (pane, _) in tab.chat_panes() {
            let Some(made) = self.chat_tabs.views.get_mut(&pane) else {
                continue;
            };
            if made.moving != to {
                made.moving.clone_from(&to);
                let (composer, to) = (made.view.read(cx).composer.clone(), to.clone());
                composer.update(cx, |composer, cx| composer.set_moving(to, cx));
            }
        }
    }

    /// Tells the shown tab's chats where they work, once the right panel holds its checkout,
    /// which it does of this machine's alone.
    fn tell_chats_where_they_work(&mut self, cx: &mut Context<Self>) {
        let (Some(project), Some(unit)) = (self.workspace.project(), self.workspace.branch())
        else {
            return;
        };
        let Some(folder) = unit.local() else {
            return;
        };
        let held = self.right_panel.checkout_at(folder);
        let (Some(checkout), Some(tab)) = (held, unit.shown_tab()) else {
            return;
        };
        let place = Workplace {
            branch: unit.name(),
            folder: folder.to_owned(),
            project: project.key.clone(),
            is_main: unit.is_main(),
            checkout: checkout.clone(),
        };
        for (pane, _) in tab.chat_panes() {
            let Some(made) = self.chat_tabs.views.get_mut(&pane) else {
                continue;
            };
            if made.place.as_ref() != Some(&place) {
                made.place = Some(place.clone());
                let place = place.clone();
                made.view.update(cx, |view, cx| view.set_place(place, cx));
            }
        }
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
        let Some(chats) = self.chat_tabs.of(&seat.host).cloned() else {
            return;
        };
        let at = (worktree.clone(), seat.path.clone());
        let (thread, provider) = (chat.thread, chat.provider);
        let view = cx.new(|cx| ChatView::new(chats, at, place, thread, provider, window, cx));
        let events = cx.subscribe_in(
            &view,
            window,
            move |this, _, event, window, cx| match event {
                ChatViewEvent::Created(id) => this.chat_created(pane, id, cx),
                ChatViewEvent::ProviderChanged(provider) => {
                    if this.workspace.set_chat_provider(pane, provider) {
                        cx.notify();
                    }
                }
                ChatViewEvent::OpenFile(path) => {
                    this.open_file(Place::file(path.clone()), true, true, window, cx);
                }
                ChatViewEvent::RunScript { script, folder } => {
                    this.run_script(folder.clone(), script, cx);
                }
            },
        );
        if let Some((_, text)) = self.chat_tabs.say_next.take_if(|(next, _)| *next == pane) {
            let composer = view.read(cx).composer.clone();
            cx.defer_in(window, move |_, window, cx| {
                composer.update(cx, |composer, cx| composer.say(&text, window, cx));
            });
        }
        let header = view.read(cx).header();
        let made = Made {
            view,
            header,
            seat: seat.clone(),
            place: None,
            seen: Cell::new(true),
            moving: None,
            _events: events,
        };
        self.chat_tabs.views.insert(pane, made);
    }

    /// Hands `action`, heard at the window, on to the chat the person is in, where the
    /// workspace shows it.
    pub(super) fn tell_chat(
        &mut self,
        action: &dyn Action,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let chat = (self.focused_pane(window, cx))
            .and_then(|pane| self.chat_tabs.view(pane))
            .map(|chat| chat.focus_handle(cx));
        match chat {
            Some(chat) if !chat.contains_focused(window, cx) => {
                chat.dispatch_action(action, window, cx);
            }
            _ => cx.propagate(),
        }
    }

    /// Opens a new chat on the selected checkout, on the person's provider and where they have
    /// its chats run, and says `text` to it: as its composer would in Koyo's chat view, and as
    /// its first message in the provider's own CLI.
    pub(crate) fn ask_new_chat(&mut self, text: String, cx: &mut Context<Self>) {
        let pane = self.chat_pane(cx);
        let cli = pane.cli_chat().map(|chat| chat.terminal);
        self.open_new_chat(pane, cx);
        match cli {
            Some(terminal) => self.terminals.ask(terminal, text),
            None => self.chat_tabs.say_next = self.shown_tab_key().map(|pane| (pane, text)),
        }
    }

    /// Shows `host`'s thread `id`: the tab showing it already, or a new one on its checkout. The
    /// pane that shows it; `None` if there's no such chat, or its checkout isn't listed.
    pub(crate) fn open_chat(
        &mut self,
        host: HostId,
        id: &ThreadId,
        cx: &mut Context<Self>,
    ) -> Option<u64> {
        if let Some((at, pane)) = self.workspace.find_chat_pane(host, id) {
            self.pick_tab(at.0, at.1, at.2, cx);
            return Some(pane);
        }
        let (cwd, provider) = {
            let chats = self.chat_tabs.of(&host)?.read(cx);
            let summary = chats.summary(id)?;
            (PathBuf::from(&summary.cwd), summary.provider.clone())
        };
        let at = Seat { host, path: cwd };
        self.add_chat(&at, id.clone(), &provider, true, cx)
    }

    /// Thread `id` on `provider` in a new tab on the checkout `worktree`, of its host, shown with
    /// the keyboard if `select`. The pane that shows it; `None` if its checkout isn't listed.
    pub(crate) fn add_chat(
        &mut self,
        worktree: &Seat,
        id: ThreadId,
        provider: &str,
        select: bool,
        cx: &mut Context<Self>,
    ) -> Option<u64> {
        let pane = (self.workspace).add_chat_tab(worktree, id, provider, select)?;
        self.follow_chats(cx);
        Some(pane)
    }

    /// This machine's chats, as app control asks after them and the Settings pages set up.
    pub(crate) fn chats(&self) -> &Entity<Chats> {
        &self.chat_tabs.by_host[&HostId::This].chats
    }

    /// `host`'s chats, while the window follows them, as app control asks after a worktree's.
    pub(crate) fn chats_on(&self, host: &HostId) -> Option<&Entity<Chats>> {
        self.chat_tabs.of(host)
    }

    /// What this machine's agent host last said of the provider it knows as `id`, as the
    /// Settings pages show it: none before it said anything (`Chats::provider_status`).
    pub(crate) fn provider_status<'a>(&self, id: &str, cx: &'a App) -> Option<&'a ProviderStatus> {
        self.chats().read(cx).provider_status(id, cx)
    }

    /// What `host`'s agent host last said of every provider.
    pub(crate) fn provider_statuses(&self, host: &HostId, cx: &App) -> Vec<ProviderStatus> {
        let chats = self.chat_tabs.of(host);
        chats.map(|chats| chats.read(cx).providers().read(cx).clone()).unwrap_or_default()
    }

    /// Reaches `host`'s agent host, which says which agents are ready, as a new chat is about
    /// to be asked for there.
    pub(crate) fn reach_chats(&self, host: &HostId, cx: &mut Context<Self>) {
        if let Some(chats) = self.chat_tabs.of(host) {
            chats.update(cx, Chats::connect);
        }
    }

    /// The chats of the checkout `worktree`, of its host, no tab shows, latest first, with their
    /// titles.
    pub(crate) fn chats_without_tabs(
        &self,
        worktree: &Seat,
        cx: &App,
    ) -> Vec<(ThreadId, SharedString)> {
        let tabs = &self.chat_tabs;
        let Some(chats) = tabs.of(&worktree.host) else {
            return Vec::new();
        };
        let mut recent = chats.read(cx).latest_first(Some(&worktree.path));
        recent.retain(|summary| !tabs.shown.contains(&(worktree.host, summary.id.clone())));
        recent.truncate(RECENT_CHATS);
        (recent.into_iter())
            .map(|summary| (summary.id.clone(), chat_title(summary).to_owned().into()))
            .collect()
    }

    /// The first send of pane `pane` made its thread, which its host made with its tab open.
    pub(crate) fn chat_created(&mut self, pane: u64, id: &ThreadId, cx: &mut Context<Self>) {
        let Some(host) = self.workspace.host_of_pane(pane) else {
            return;
        };
        self.workspace.set_chat(pane, id.clone());
        self.chat_tabs.shown.insert((host, id.clone()));
        if let Some(chats) = self.chat_tabs.of(&host) {
            chats.update(cx, |chats, cx| chats.placed(id, cx));
        }
        self.follow_chats(cx);
    }

    /// The tabs follow each host's summaries: which chats have tabs, as the host says, and a
    /// tab's title is its chat's, once it has one.
    pub(crate) fn follow_chats(&mut self, cx: &mut Context<Self>) {
        let hosts: Vec<(HostId, Entity<Chats>)> = (self.chat_tabs.hosts())
            .map(|(host, chats)| (host, chats.clone()))
            .collect();
        for (host, chats) in hosts {
            self.follow_tabs(host, &chats, cx);
            let chats = chats.read(cx);
            self.workspace.sync_chats(host, |id| {
                chats
                    .summary(id)
                    .map(|summary| (summary.title.as_str(), summary.provider.as_str()))
            });
        }
        cx.notify();
    }

    /// The panes follow which of `host`'s chats it says have tabs: a chat whose tab is open that
    /// no pane shows gets one on its checkout, once that's listed, in the order the chats were
    /// made; the panes of a chat whose tab closed, or of one the host no longer has once it
    /// listed its chats, go. A pane the host wasn't told of yet, one being closed, and a chat
    /// with a request of this client unsettled wait (`Chats::tab_settled`).
    fn follow_tabs(&mut self, host: HostId, chats: &Entity<Chats>, cx: &mut Context<Self>) {
        let in_panes = ChatTabs::shown_by(&self.workspace, &[]);
        let (closed, mut opened) = {
            let chats = chats.read(cx);
            let told = &self.chat_tabs.shown;
            let closed: Vec<ThreadId> = (told.iter())
                .filter(|(on, _)| *on == host)
                .map(|(_, id)| id)
                .filter(|id| chats.tab_settled(id, false))
                .filter(|id| match chats.summary(id) {
                    Some(summary) => !summary.tab_open,
                    None => chats.knows(id) == Some(false),
                })
                .cloned()
                .collect();
            let shown: HashSet<&ThreadId> = (told.iter().chain(&in_panes))
                .filter(|(on, _)| *on == host)
                .map(|(_, id)| id)
                .collect();
            let opened: Vec<(ThreadId, PathBuf, String)> = (chats.summaries.values())
                .filter(|summary| summary.tab_open && chats.tab_settled(&summary.id, true))
                .filter(|summary| !shown.contains(&summary.id))
                .map(|summary| {
                    let cwd = PathBuf::from(&summary.cwd);
                    (summary.id.clone(), cwd, summary.provider.clone())
                })
                .collect();
            (closed, opened)
        };
        opened.sort();
        for id in closed {
            self.workspace.close_chat_panes(host, &id);
            self.chat_tabs.shown.remove(&(host, id));
        }
        for (id, cwd, provider) in opened {
            let at = Seat { host, path: cwd };
            if (self.workspace).add_chat_tab(&at, id.clone(), &provider, false).is_some() {
                self.chat_tabs.shown.insert((host, id));
            }
        }
    }

    pub(super) fn close_chat_tabs(&mut self, host: HostId, id: &ThreadId, cx: &mut Context<Self>) {
        self.workspace.close_chat_panes(host, id);
        cx.notify();
    }
}
