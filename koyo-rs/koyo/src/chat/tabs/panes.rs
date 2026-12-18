//! Chat tabs on the windows and the app: a chat opened on its host's checkout, in the window
//! that asks, and the panes following what each host says of its chats' tabs, whichever window
//! holds them.

use std::collections::HashSet;
use std::path::PathBuf;

use gpui_kit::{App, Context, Entity, SharedString};
use koyo_agent::ids::ThreadId;
use koyo_agent::methods::ProviderStatus;

use super::super::Chats;
use super::{ChatTabs, RECENT_CHATS};
use crate::model::chat_title;
use crate::place::{HostId, Seat};
use crate::shell::{Shared, Shell};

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

    /// Shows `host`'s thread `id`: the tab showing it already, or a new one on its checkout. The
    /// pane that shows it; `None` if there's no such chat, or its checkout isn't listed.
    pub(crate) fn open_chat(
        &mut self,
        host: HostId,
        id: &ThreadId,
        cx: &mut Context<Self>,
    ) -> Option<u64> {
        if let Some((at, pane)) = self.shared.read(cx).workspace.find_chat_pane(host, id) {
            self.pick_tab(at.0, at.1, at.2, cx);
            return Some(pane);
        }
        let (cwd, provider) = {
            let chats = self.shared.read(cx).chat_tabs.of(&host)?.read(cx);
            let summary = chats.summary(id)?;
            (PathBuf::from(&summary.cwd), summary.provider.clone())
        };
        let at = Seat { host, path: cwd };
        self.shared.update(cx, |shared, cx| {
            shared.add_chat(&at, id.clone(), &provider, true, cx)
        })
    }
}

impl Shared {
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

    /// `host`'s chats, while the app follows them, as app control asks after a worktree's.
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
