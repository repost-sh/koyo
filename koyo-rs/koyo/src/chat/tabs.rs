//! Chat tabs on the shell (`docs/chat.md` 5.2). A chat pane's view is made when it's first shown.
//! Which chats have a tab follows from what the panes show, whichever way a tab came or went,
//! and the host is told, so the tabs come back with the app.

use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use futures::StreamExt as _;
use gpui_kit::{
    AnyView, App, AppContext as _, Context, Div, Entity, InteractiveElement as _, SharedString,
    Subscription, Task,
};
use koyo_agent::protocol::ids::ThreadId;
use koyo_agent::protocol::model::ThreadSummary;

use super::view::ChatView;
use super::view::details::{self, ToggleDetails, Workplace};
use super::{Chats, ChatsEvent};
use crate::model::{Pane, Workspace, chat_title, titles_at_work};
use crate::native::notifications;
use crate::settings::SetUpCli;
use crate::shell::{Shared, Shell};

mod views;

/// Shows the chat a person clicked a notification of, or only brings Koyo to the front for a
/// notice about anything else, for as long as the shell's there.
pub fn notifications_clicked(cx: &mut Context<Shell>) -> Option<Task<()>> {
    let mut clicks = notifications::clicks()?;
    Some(cx.spawn(async move |shell, cx| {
        while let Some(name) = clicks.next().await {
            let shown = shell.update(cx, |shell, cx| {
                if let Some(thread) = notifications::chat_of(&name) {
                    shell.open_chat(&ThreadId(thread.to_owned()), cx);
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
    pub(super) chats: Entity<Chats>,
    /// Each chat pane's view once it's shown, by the pane's id.
    views: HashMap<u64, Made>,
    /// The threads the panes show.
    shown: HashSet<ThreadId>,
    /// The chats that run in their provider's own CLI that a pane shows or a closed tab holds:
    /// one of neither can't come back.
    in_clis: HashSet<String>,
    /// The threads of panes the window brought back that the host hasn't yet said it still
    /// has (`restore_chats`).
    unconfirmed: HashSet<ThreadId>,
    /// What a pane's chat is told as soon as its view is made: the launcher's message.
    say_next: Option<(u64, String)>,
    _followed: Subscription,
}

/// A chat pane's view whose sight changed, and whether it's in sight now.
pub(crate) struct ChatSighted {
    view: Entity<ChatView>,
    now: bool,
}

impl ChatSighted {
    /// Tells the view whether it's in sight now.
    pub(crate) fn tell(self, cx: &mut App) {
        let now = self.now;
        self.view.update(cx, |view, cx| view.set_in_sight(now, cx));
    }
}

struct Made {
    view: Entity<ChatView>,
    /// The card's controls the view puts in its pane's header, and its card, which the window's
    /// right sidebar shows: kept here so the shell draws them without reaching into the view.
    header: AnyView,
    card: AnyView,
    /// Where the view was last told it works, compared here and not in the view: the shell is
    /// drawn again whenever a view it reached into while rendering changes, which a chat's
    /// does as its answer arrives (`budget.rs`).
    place: Option<Workplace>,
    /// Whether the view was last told it's in sight, compared here for the same reason.
    seen: Cell<bool>,
    /// What the app hears of the view, and what the window holding its tab does
    /// (`views.rs`).
    _hearing: [Subscription; 2],
}

impl ChatTabs {
    pub fn new(cx: &mut Context<Shared>) -> Self {
        let chats = cx.new(Chats::new);
        let _followed = cx.subscribe(&chats, |this, _, event, cx| match event {
            ChatsEvent::Summaries => this.follow_chats(cx),
            ChatsEvent::Providers | ChatsEvent::Unreached => cx.notify(),
            ChatsEvent::Removed(id) => this.close_chat_tabs(id, cx),
            ChatsEvent::News { id, title, said } => {
                notifications::post(&notifications::chat(&id.0), title, said);
            }
        });
        ChatTabs {
            chats,
            views: HashMap::new(),
            shown: HashSet::new(),
            in_clis: HashSet::new(),
            unconfirmed: HashSet::new(),
            say_next: None,
            _followed,
        }
    }

    /// The view of chat pane `pane`, once it's made.
    pub fn view(&self, pane: u64) -> Option<&Entity<ChatView>> {
        self.views.get(&pane).map(|made| &made.view)
    }

    /// What chat pane `pane` adds to its header, once its view is made: the card's controls.
    pub fn header(&self, pane: u64) -> Option<AnyView> {
        self.views.get(&pane).map(|made| made.header.clone())
    }

    /// The card of chat pane `pane`, once its view is made, for the window's right sidebar.
    pub fn card(&self, pane: u64) -> Option<AnyView> {
        self.views.get(&pane).map(|made| made.card.clone())
    }

    /// The chat panes' views whose sight changed, as `seen` says of each pane it decides on,
    /// noted as told: a window decides on the panes of the tabs it holds alone, `seen` saying
    /// nothing of the others.
    pub(crate) fn sight_changed(&self, seen: impl Fn(u64) -> Option<bool>) -> Vec<ChatSighted> {
        (self.views.iter())
            .filter_map(|(pane, made)| {
                let now = seen(*pane)?;
                let view = made.view.clone();
                (made.seen.replace(now) != now).then_some(ChatSighted { view, now })
            })
            .collect()
    }

    /// A pane the window brought back shows thread `id` (`shell/kept.rs`): it keeps it if the
    /// host still has the chat, which its list says.
    pub(crate) fn bring_back(&mut self, id: &ThreadId) {
        self.unconfirmed.insert(id.clone());
    }

    /// Follows what the panes show, after any change to them: the views of panes gone are let
    /// go, and the host hears of a thread no pane shows now or one shown again. It's told even
    /// if its last word says so already, as that word may be about to change. Says how many
    /// views it let go of and threads it told of.
    pub fn retain(&mut self, workspace: &Workspace, cx: &mut Context<Shared>) -> usize {
        let panes: HashSet<u64> = workspace.chat_panes().map(|(pane, _)| pane).collect();
        let held = self.views.len();
        self.views.retain(|pane, _| panes.contains(pane));
        let let_go = held - self.views.len();
        self.forget_chats_gone(workspace, cx);
        let shown = Self::shown_by(workspace, &[]);
        if shown == self.shown {
            return let_go;
        }
        let told = self.shown.symmetric_difference(&shown).count();
        self.chats.update(cx, |chats, cx| {
            for gone in self.shown.difference(&shown) {
                chats.tab_closed(gone, cx);
            }
            for new in shown.difference(&self.shown) {
                chats.set_tab_open(new, true, cx);
            }
        });
        self.shown = shown;
        let_go + told
    }

    /// Has the host forget the chats in their provider's own CLI that no pane of `workspace`
    /// shows and no closed tab holds any more.
    fn forget_chats_gone(&mut self, workspace: &Workspace, cx: &mut Context<Shared>) {
        let held: HashSet<String> = workspace.cli_chat_ids().map(str::to_owned).collect();
        if held == self.in_clis {
            return;
        }
        let before = std::mem::replace(&mut self.in_clis, held);
        let gone: Vec<&String> = before.difference(&self.in_clis).collect();
        self.chats.update(cx, |chats, cx| {
            for chat in &gone {
                chats.forget_cli(chat, cx);
            }
        });
    }

    /// The threads `workspace`'s panes show, but for `leaving`.
    pub(crate) fn shown_by(workspace: &Workspace, leaving: &[&Pane]) -> HashSet<ThreadId> {
        (workspace.chat_panes())
            .filter(|(pane, _)| leaving.iter().all(|gone| gone.id != *pane))
            .filter_map(|(_, thread)| thread.cloned())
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
        let chats = self.chats.read(cx);
        let at_work = |id: &ThreadId| chats.summary(id).is_some_and(ThreadSummary::at_work);
        if !panes.iter().filter_map(|pane| pane.chat()).any(at_work) {
            return Vec::new();
        }
        let kept = Self::shown_by(workspace, panes);
        titles_at_work(self.shown.difference(&kept).filter_map(|id| chats.summary(id)))
    }
}

/// Has the window's root hear the key that opens and closes the chats' details, wherever the
/// keyboard is: the sidebar is every chat's. And what the Chat settings ask of the agent
/// host, which the window's chats reach.
pub fn heard_at_window(root: Div, cx: &mut Context<Shell>) -> Div {
    root.on_action(|_: &ToggleDetails, _, cx| details::toggle(cx))
        .on_action(
            cx.listener(|shell, SetUpCli(provider, on): &SetUpCli, _, cx| {
                let chats = shell.shared.read(cx).chats().clone();
                chats.update(cx, |chats, cx| chats.set_up_cli(provider.id(), *on, cx));
            }),
        )
}

impl Shell {
    /// Opens a new chat on the selected checkout, on the person's provider and where they have
    /// its chats run, and says `text` to it: as its composer would in Koyo's chat view, and as
    /// its first message in the provider's own CLI.
    pub(crate) fn ask_new_chat(&mut self, text: String, cx: &mut Context<Self>) {
        let pane = self.shared.update(cx, Shared::chat_pane);
        let cli = pane.cli_chat().map(|chat| chat.terminal);
        self.open_new_chat(pane, cx);
        let by = self.win;
        self.shared.update(cx, |shared, _| match cli {
            Some(terminal) => shared.terminals.ask(terminal, text),
            None => shared.chat_tabs.say_next = shared.shown_tab_key(by).map(|pane| (pane, text)),
        });
    }

    /// Shows thread `id`: the tab showing it already, or a new one on its checkout. The pane that
    /// shows it; `None` if there's no such chat, or its checkout isn't listed.
    pub(crate) fn open_chat(&mut self, id: &ThreadId, cx: &mut Context<Self>) -> Option<u64> {
        if let Some((at, pane)) =
            (self.shared.read(cx).workspace).find_pane(|pane| pane.chat() == Some(id))
        {
            self.pick_tab(at.0, at.1, at.2, cx);
            return Some(pane);
        }
        let (cwd, provider) = {
            let chats = self.shared.read(cx).chat_tabs.chats.read(cx);
            let summary = chats.summary(id)?;
            (PathBuf::from(&summary.cwd), summary.provider.clone())
        };
        self.shared.update(cx, |shared, cx| {
            shared.add_chat(&cwd, id.clone(), &provider, true, cx)
        })
    }
}

impl Shared {
    /// Thread `id` on `provider` in a new tab on the checkout at `cwd`, shown with the keyboard if
    /// `select`. The pane that shows it; `None` if its checkout isn't listed.
    pub(crate) fn add_chat(
        &mut self,
        cwd: &Path,
        id: ThreadId,
        provider: &str,
        select: bool,
        cx: &mut Context<Self>,
    ) -> Option<u64> {
        let pane = self.workspace.add_chat_tab(cwd, id, provider, select)?;
        self.follow_chats(cx);
        Some(pane)
    }

    /// The chats, as app control asks after them.
    pub(crate) fn chats(&self) -> &Entity<Chats> {
        &self.chat_tabs.chats
    }

    /// Reaches the agent host, which says which agents are ready, as a new chat is about to be
    /// asked for.
    pub(crate) fn reach_chats(&self, cx: &mut Context<Self>) {
        self.chat_tabs.chats.update(cx, Chats::connect);
    }

    /// The chats of the checkout at `worktree` no tab shows, latest first, with their titles.
    pub(crate) fn chats_without_tabs(
        &self,
        worktree: &Path,
        cx: &App,
    ) -> Vec<(ThreadId, SharedString)> {
        let tabs = &self.chat_tabs;
        let mut recent = tabs.chats.read(cx).latest_first(Some(worktree));
        recent.retain(|summary| !tabs.shown.contains(&summary.id));
        recent.truncate(RECENT_CHATS);
        (recent.into_iter())
            .map(|summary| (summary.id.clone(), chat_title(summary).to_owned().into()))
            .collect()
    }

    /// The first send of pane `pane` made its thread.
    fn chat_created(&mut self, pane: u64, id: ThreadId, cx: &mut Context<Self>) {
        self.workspace.set_chat(pane, id);
        self.follow_chats(cx);
    }

    /// The tabs follow the summaries, and what's listed: the chats that had tabs when the app
    /// last ran get them, and a tab's title is its chat's, once it has one.
    pub(crate) fn follow_chats(&mut self, cx: &mut Context<Self>) {
        self.restore_chats(cx);
        let chats = self.chat_tabs.chats.read(cx);
        self.workspace.sync_chats(|id| {
            chats
                .summary(id)
                .map(|summary| (summary.title.as_str(), summary.provider.as_str()))
        });
        cx.notify();
    }

    /// Brings back the chats that had tabs, each once its checkout is listed. One a pane shows
    /// already, brought back with the window where it was or made while the first list was on
    /// its way, has what it came for; and a pane the window brought back for a chat the host
    /// no longer has, deleted while the window was closed, goes.
    fn restore_chats(&mut self, cx: &mut Context<Self>) {
        let chats = self.chat_tabs.chats.clone();
        let told: Vec<(ThreadId, bool)> = {
            let chats = chats.read(cx);
            (self.chat_tabs.unconfirmed.iter())
                .filter_map(|id| Some((id.clone(), chats.knows(id)?)))
                .collect()
        };
        for (id, kept) in told {
            self.chat_tabs.unconfirmed.remove(&id);
            if !kept {
                self.workspace.close_chat_panes(&id);
            }
        }
        let waiting: Vec<(ThreadId, PathBuf, String)> = {
            let chats = chats.read(cx);
            (chats.to_restore().iter())
                .filter_map(|id| {
                    let summary = chats.summary(id)?;
                    Some((
                        id.clone(),
                        PathBuf::from(&summary.cwd),
                        summary.provider.clone(),
                    ))
                })
                .collect()
        };
        if waiting.is_empty() {
            return;
        }
        let shown = ChatTabs::shown_by(&self.workspace, &[]);
        for (id, cwd, provider) in waiting {
            if shown.contains(&id)
                || self
                    .workspace
                    .add_chat_tab(&cwd, id.clone(), &provider, false)
                    .is_some()
            {
                chats.update(cx, |chats, _| chats.restored(&id));
            }
        }
    }

    fn close_chat_tabs(&mut self, id: &ThreadId, cx: &mut Context<Self>) {
        self.workspace.close_chat_panes(id);
        cx.notify();
    }
}
