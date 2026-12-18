//! Which CLI chats the windows show (`docs/cloud.md`): a host hears which window acts for each of
//! its chats from what the windows say they show, and a Cloud chat's calls of the app go to the
//! window that acts for it. A CLI chat's pane is told it shows as it comes (`OpenCliChat`), as it
//! comes back with the connection or the window's launch (`resume`, no act), and as no pane does
//! (`CloseCliChat`).

use std::collections::HashSet;

use gpui_kit::Context;
use koyo_agent::cli::{CliOpenParams, ForgetParams};
use koyo_agent::ids::CliChatId;
use koyo_agent::methods::{CliClose, CliOpen};

use super::tabs::ChatTabs;
use super::{Chats, logged};
use crate::model::Workspace;
use crate::place::HostId;
use crate::shell::Shared;

/// What a host's chats keep of its CLI chats' panes.
#[derive(Default)]
pub(super) struct Shown {
    /// The CLI chats the host was told a pane shows.
    clis: HashSet<String>,
}

impl Chats {
    /// A pane shows CLI chat `chat` now, or none does: the host is told, as it comes back with
    /// the connection or the window's launch when `resume`, which is no act on it.
    pub(super) fn cli_shown(&mut self, chat: &str, shown: bool, resume: bool, cx: &mut Context<Self>) {
        let id = CliChatId(chat.to_owned());
        if shown {
            self.shown.clis.insert(chat.to_owned());
            let params = CliOpenParams { chat: id, resume };
            logged(self.ordered::<CliOpen>(params), "telling the host a CLI chat shows", cx);
        } else if self.shown.clis.remove(chat) {
            logged(self.ordered::<CliClose>(ForgetParams { chat: id }), "telling the host a CLI chat shows no more", cx);
        }
    }

    /// The connection came back: the host hears again of every CLI chat a pane shows.
    pub(super) fn reshow_clis(&mut self, cx: &mut Context<Self>) {
        for chat in self.shown.clis.clone() {
            self.cli_shown(&chat, true, true, cx);
        }
    }
}

/// The CLI chats panes show, by host, that their hosts are told of.
#[derive(Default)]
pub(super) struct ClisShown {
    pub(super) told: HashSet<(HostId, String)>,
    /// Those the window brought back at launch, whose first showing is no act on them.
    back: HashSet<(HostId, String)>,
}

impl ChatTabs {
    /// A pane the window brought back shows `host`'s CLI chat `chat`: its host hears it shows
    /// again, which is no act on it.
    pub(crate) fn bring_back_cli(&mut self, host: HostId, chat: &str) {
        self.clis.back.insert((host, chat.to_owned()));
    }

    /// Tells each host of the CLI chats its panes came to show and no longer show.
    pub(super) fn tell_clis(&mut self, workspace: &Workspace, cx: &mut Context<Shared>) {
        let shown: HashSet<(HostId, String)> = (workspace.cli_chats())
            .map(|(unit, pane)| (unit.host, pane.chat.id.clone()))
            .collect();
        if shown == self.clis.told {
            return;
        }
        let gone: Vec<(HostId, String)> = self.clis.told.difference(&shown).cloned().collect();
        let new: Vec<(HostId, String)> = shown.difference(&self.clis.told).cloned().collect();
        for (host, chat, now) in (gone.into_iter().map(|(host, chat)| (host, chat, false)))
            .chain(new.into_iter().map(|(host, chat)| (host, chat, true)))
        {
            let resume = now && self.clis.back.remove(&(host, chat.clone()));
            if let Some(chats) = self.of(&host).cloned() {
                chats.update(cx, |chats, cx| chats.cli_shown(&chat, now, resume, cx));
            }
        }
        self.clis.told = shown;
    }
}
