//! Chat tabs on the shell (`docs/chat.md` 5.2). A chat pane's view is made when it's first shown.
//! Which chats have a tab follows from what the panes show, whichever way a tab came or went,
//! and the host is told; and the panes follow what the host says of each chat's tab, whichever
//! client changed it (`settle.rs`), so the tabs come back with the app and close everywhere.
//! Each host has its chats, this machine's always and a member's while the hosts registry has it
//! (`docs/remote.md` 6.1): a chat is its host's thread, and a pane on a host's checkout shows
//! that host's chat, so the same thread id on two hosts is two chats.

mod panes;

use std::cell::Cell;
use std::collections::{HashMap, HashSet};

use futures::StreamExt as _;
use gpui_kit::{
    AnyView, App, AppContext as _, Context, Div, Entity, InteractiveElement as _, SharedString,
    Subscription, Task,
};
use koyo_agent::protocol::ids::ThreadId;
use koyo_agent::protocol::model::ThreadSummary;

use super::view::details::{OpenIn, ToggleDetails, Workplace};
use super::view::ChatView;
use super::pipes::ClisShown;
use super::{Chats, ChatsEvent};
use crate::hosts::Hosts;
use crate::model::{Pane, Workspace, titles_at_work};
use crate::native::notifications;
use crate::place::{HostId, Seat};
use crate::settings::SetUpCli;
use crate::shell::Shell;

/// A chat: its host, and its thread there.
pub(crate) type ShownChat = (HostId, ThreadId);

/// How a notification names `host`: "this" for this machine, else the member's key.
fn named(host: HostId) -> String {
    match host {
        HostId::This => "this".to_owned(),
        HostId::Member(key) => key.to_string(),
    }
}

/// Shows the chat a person clicked a notification of, or only brings Koyo to the front for a
/// notice about anything else, for as long as the shell's there.
fn notifications_clicked(cx: &mut Context<Shell>) -> Option<Task<()>> {
    let mut clicks = notifications::clicks()?;
    Some(cx.spawn(async move |shell, cx| {
        while let Some(name) = clicks.next().await {
            let shown = shell.update(cx, |shell, cx| {
                if let Some((host, thread)) = notifications::chat_of(&name) {
                    let host = (Hosts::global(cx).all())
                        .map(crate::hosts::Host::id)
                        .find(|id| named(*id) == host);
                    if let Some(host) = host {
                        shell.open_chat(host, &ThreadId(thread.to_owned()), cx);
                    }
                }
                cx.activate(true);
            });
            if shown.is_err() {
                return;
            }
        }
    }))
}

/// How many chats with no tab the launcher is given to list.
const RECENT_CHATS: usize = 6;

pub struct ChatTabs {
    /// Each host's chats, and what follows them.
    by_host: HashMap<HostId, OfHost>,
    /// Each chat pane's view once it's shown, by the pane's id.
    views: HashMap<u64, Made>,
    /// The chats the panes show, as their hosts were told or told the app.
    shown: HashSet<ShownChat>,
    /// The chats that run in their provider's own CLI that a pane shows or a closed tab holds,
    /// each with the host it runs on: one of neither can't come back.
    in_clis: HashMap<String, HostId>,
    /// The chats in a CLI the window let go of, each with its host, which forgets it once it's
    /// sure no terminal of theirs runs (`terminals/chat.rs`).
    letting_go: HashMap<String, HostId>,
    /// What a pane's chat is told as soon as its view is made: the launcher's message.
    say_next: Option<(u64, String)>,
    /// The CLI chats panes show, which their hosts are told of.
    pub(super) clis: ClisShown,
    _clicked: Option<Task<()>>,
}

/// A host's chats, and what the shell follows of them.
struct OfHost {
    chats: Entity<Chats>,
    _followed: Subscription,
}

struct Made {
    view: Entity<ChatView>,
    /// The card's controls the view puts in its pane's header, kept here so the shell draws them
    /// without reaching into the view.
    header: AnyView,
    /// The checkout it was made for, on its host: a view whose checkout moved to another host
    /// is made again there.
    seat: Seat,
    /// Where the view was last told it works, compared here and not in the view: the shell is
    /// drawn again whenever a view it reached into while rendering changes, which a chat's
    /// does as its answer arrives (`budget.rs`).
    place: Option<Workplace>,
    /// Whether the view was last told it's in sight, compared here for the same reason.
    seen: Cell<bool>,
    /// The host its worktree was last told it's under way to, compared here for the same reason.
    moving: Option<SharedString>,
    _events: Subscription,
}

/// The shell follows `host`'s `chats`.
fn followed(host: HostId, chats: Entity<Chats>, cx: &mut Context<Shell>) -> OfHost {
    let _followed = cx.subscribe(&chats, move |this, _, event, cx| match event {
        ChatsEvent::Summaries => this.follow_chats(cx),
        ChatsEvent::Providers | ChatsEvent::Unreached => cx.notify(),
        ChatsEvent::Removed(id) => this.close_chat_tabs(host, id, cx),
        ChatsEvent::PipeWanted(wanted) => this.pipe_wanted(host, wanted, cx),
        ChatsEvent::News { id, title, said } => {
            notifications::post(&notifications::chat(&named(host), &id.0), title, said);
        }
    });
    OfHost { chats, _followed }
}

impl ChatTabs {
    pub fn new(cx: &mut Context<Shell>) -> Self {
        let _clicked = notifications_clicked(cx);
        let mut tabs = ChatTabs {
            by_host: HashMap::new(),
            views: HashMap::new(),
            shown: HashSet::new(),
            in_clis: HashMap::new(),
            letting_go: HashMap::new(),
            say_next: None,
            clis: ClisShown::default(),
            _clicked,
        };
        tabs.follow_hosts(cx);
        tabs
    }

    /// `host`'s chats, while it's known.
    pub(crate) fn of(&self, host: &HostId) -> Option<&Entity<Chats>> {
        self.by_host.get(host).map(|of| &of.chats)
    }

    /// Each host's chats.
    pub(crate) fn hosts(&self) -> impl Iterator<Item = (HostId, &Entity<Chats>)> {
        self.by_host.iter().map(|(host, of)| (*host, &of.chats))
    }

    /// The view of chat pane `pane`, once it's made.
    pub fn view(&self, pane: u64) -> Option<&Entity<ChatView>> {
        self.views.get(&pane).map(|made| &made.view)
    }

    /// What chat pane `pane` adds to its header, once its view is made: the card's controls.
    pub fn header(&self, pane: u64) -> Option<AnyView> {
        self.views.get(&pane).map(|made| made.header.clone())
    }

    /// Tells each chat pane's view whether it's in sight now, as `seen` says of its pane, when
    /// that changed.
    pub(crate) fn tell_sight(&self, seen: impl Fn(u64) -> bool, cx: &mut App) {
        for (pane, made) in &self.views {
            let now = seen(*pane);
            if made.seen.replace(now) != now {
                made.view.update(cx, |view, cx| view.set_in_sight(now, cx));
            }
        }
    }

    /// A pane the window brought back shows `host`'s thread `id` (`shell/kept.rs`): the host
    /// had its tab open as the app last ran, so it isn't told again, and the pane goes once the
    /// host says the tab closed meanwhile, or that it has no such chat.
    pub(crate) fn bring_back(&mut self, host: HostId, id: &ThreadId) {
        self.shown.insert((host, id.clone()));
    }

    /// Follows the hosts as the registry has them now: a host new to the window has its chats,
    /// and one gone takes its chats with it.
    pub(crate) fn follow_hosts(&mut self, cx: &mut Context<Shell>) {
        let registered: Vec<HostId> = Hosts::global(cx).all().map(crate::hosts::Host::id).collect();
        self.by_host.retain(|id, _| registered.contains(id));
        for host in registered {
            if self.by_host.contains_key(&host) {
                continue;
            }
            let chats = cx.new(|cx| Chats::of(host, cx));
            self.by_host.insert(host, followed(host, chats, cx));
        }
    }

    /// Follows what the panes show, after any change to them: the views of panes gone, and of
    /// those whose checkout moved to another host, are let go, the latter to be made again
    /// there (`docs/hosts.md` 6.3), and each host hears of a thread no pane shows now or one
    /// shown again. It's told even
    /// if its last word says so already, as that word may be about to change. Says how many
    /// views it let go of and threads it told of.
    pub fn retain(&mut self, workspace: &Workspace, cx: &mut Context<Shell>) -> usize {
        let panes: HashMap<u64, Seat> = workspace.chat_pane_seats().collect();
        let held = self.views.len();
        self.views.retain(|pane, made| panes.get(pane) == Some(&made.seat));
        let let_go = held - self.views.len();
        self.tell_clis(workspace, cx);
        let shown = Self::shown_by(workspace, &[]);
        if shown == self.shown {
            return let_go;
        }
        let told = self.shown.symmetric_difference(&shown).count();
        for (host, of) in &self.by_host {
            let on = |chat: &&ShownChat| chat.0 == *host;
            let gone: Vec<&ShownChat> = self.shown.difference(&shown).filter(on).collect();
            let new: Vec<&ShownChat> = shown.difference(&self.shown).filter(on).collect();
            if gone.is_empty() && new.is_empty() {
                continue;
            }
            of.chats.update(cx, |chats, cx| {
                for (_, id) in gone {
                    chats.tab_closed(id, cx);
                }
                for (_, id) in new {
                    chats.set_tab_open(id, true, cx);
                }
            });
        }
        self.shown = shown;
        let_go + told
    }

    /// The chats in their provider's own CLI the window holds now, in a pane or a closed tab,
    /// are `held`, each with the host of its checkout, none for one no checkout listed holds,
    /// which runs where it ran: one held before and not now is let go of, and one held again
    /// no longer is. The chats let go of that their hosts haven't forgotten, with their hosts.
    pub(crate) fn hold_cli_chats(
        &mut self,
        held: Vec<(String, Option<HostId>)>,
    ) -> Vec<(HostId, String)> {
        let held: HashMap<String, HostId> = (held.into_iter())
            .filter_map(|(chat, host)| {
                let host = host.or_else(|| self.in_clis.get(&chat).copied())?;
                Some((chat, host))
            })
            .collect();
        let let_go: Vec<(String, HostId)> = (self.in_clis.iter())
            .filter(|(chat, _)| !held.contains_key(*chat))
            .map(|(chat, host)| (chat.clone(), *host))
            .collect();
        self.letting_go.extend(let_go);
        self.letting_go.retain(|chat, _| !held.contains_key(chat));
        self.in_clis = held;
        (self.letting_go.iter()).map(|(chat, host)| (*host, chat.clone())).collect()
    }

    /// The hosts of the chats in a CLI `gone` forget them: they can't come back.
    pub(crate) fn forget_cli(&mut self, gone: &[(HostId, String)], cx: &mut Context<Shell>) {
        for (host, chat) in gone {
            self.letting_go.remove(chat);
            if let Some(chats) = self.of(host) {
                chats.update(cx, |chats, cx| chats.forget_cli(chat, cx));
            }
        }
    }

    /// The chats `workspace`'s panes show, but for `leaving`.
    pub(crate) fn shown_by(workspace: &Workspace, leaving: &[&Pane]) -> HashSet<ShownChat> {
        (workspace.chat_panes())
            .filter(|(pane, _, _)| leaving.iter().all(|gone| gone.id != *pane))
            .filter_map(|(_, host, thread)| Some((host, thread?.clone())))
            .collect()
    }

    /// The titles of the chats at work that closing `panes` of `workspace` stops: those no
    /// other pane shows, as `retain` finds once they're gone.
    pub(crate) fn closing_stops(
        &self,
        workspace: &Workspace,
        panes: &[&Pane],
        cx: &App,
    ) -> Vec<String> {
        let summary = |(host, id): &ShownChat| -> Option<&ThreadSummary> {
            self.of(host)?.read(cx).summary(id)
        };
        let closing = (workspace.chat_panes())
            .filter(|(pane, _, _)| panes.iter().any(|closed| closed.id == *pane))
            .filter_map(|(_, host, thread)| Some((host, thread?.clone())));
        if !closing.into_iter().any(|chat| summary(&chat).is_some_and(ThreadSummary::at_work)) {
            return Vec::new();
        }
        let kept = Self::shown_by(workspace, panes);
        titles_at_work(self.shown.difference(&kept).filter_map(summary))
    }
}

/// Has the window's root hear what a chat hears on its own root, its card's key and its
/// menu, while the keyboard isn't in the chat: at the window, as after a press on what was
/// said or another space shown. They go on to the chat the person is in. And what the Chat
/// settings ask of this machine's agent host, which alone sets Koyo up in a provider's CLI.
pub fn heard_at_window(root: Div, cx: &mut Context<Shell>) -> Div {
    root.on_action(cx.listener(|shell, action: &ToggleDetails, window, cx| {
        shell.tell_chat(action, window, cx);
    }))
    .on_action(cx.listener(|shell, action: &OpenIn, window, cx| {
        shell.tell_chat(action, window, cx);
    }))
    .on_action(cx.listener(|shell, SetUpCli(provider, on): &SetUpCli, _, cx| {
        (shell.chats()).update(cx, |chats, cx| chats.set_up_cli(provider.word(), *on, cx));
    }))
}
