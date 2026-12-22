//! Chat panes on the checkouts: each shows a thread by its id once it has one, in a tab of its
//! own or on a side of a split, and stays that thread wherever it moves.

use koyo_agent::ids::ThreadId;
use koyo_agent::model::ThreadSummary;

use koyo_term_control::CliChat;

use super::{BranchUnit, ChatPane, Content, Pane, PaneKind, Tab, TermRef, Workspace};
use crate::place::{HostId, Seat};

/// The title of chat `summary` as its tab shows it: its own, or a new chat's while it has none.
pub(crate) fn chat_title(summary: &ThreadSummary) -> &str {
    match summary.title.trim() {
        "" => PaneKind::Chat.new_tab_title(),
        title => title,
    }
}

/// The titles of the chats among `summaries` that are at work, sorted.
pub(crate) fn titles_at_work<'a>(
    summaries: impl IntoIterator<Item = &'a ThreadSummary>,
) -> Vec<String> {
    let mut titles: Vec<String> = (summaries.into_iter())
        .filter(|summary| summary.at_work())
        .map(|summary| chat_title(summary).to_owned())
        .collect();
    titles.sort();
    titles
}

impl Tab {
    /// Its chat panes' ids and the threads they show, if they have one yet, left to right.
    pub fn chat_panes(&self) -> impl Iterator<Item = (u64, Option<&ThreadId>)> {
        self.panes().into_iter().filter_map(|pane| match &pane.content {
            Content::Chat(chat) => Some((pane.id, chat.thread.as_ref())),
            _ => None,
        })
    }
}

impl Workspace {
    /// Adds a tab for thread `id` on `provider` on the checkout `worktree`, shown when
    /// `select`: its pane, unless no such checkout is listed. Its title comes from `sync_chats`.
    pub fn add_chat_tab(
        &mut self,
        worktree: &Seat,
        id: ThreadId,
        provider: &str,
        select: bool,
    ) -> Option<u64> {
        self.add_pane_tab(
            worktree,
            Pane::of(Content::Chat(ChatPane::of(id, provider))),
            select,
        )
    }

    /// Adds a tab for the chat `chat`, which runs in its provider's own CLI in `terminal` once
    /// it's open, on the checkout `worktree`, shown when `select`: its pane, unless no such
    /// checkout is listed.
    pub fn add_cli_chat_tab(
        &mut self,
        worktree: &Seat,
        chat: CliChat,
        terminal: Option<TermRef>,
        select: bool,
    ) -> Option<u64> {
        self.add_pane_tab(worktree, Pane::of_cli_chat(chat, terminal), select)
    }

    /// Every chat pane's id, the host of its checkout and the thread it shows, if it has one yet,
    /// split or not.
    pub fn chat_panes(&self) -> impl Iterator<Item = (u64, HostId, Option<&ThreadId>)> {
        (self.projects.iter())
            .flat_map(|project| &project.branches)
            .flat_map(|unit| {
                let host = unit.host;
                (unit.tabs().iter().flat_map(Tab::chat_panes))
                    .map(move |(pane, thread)| (pane, host, thread))
            })
    }

    /// Every chat pane's id, and the checkout it's on.
    pub fn chat_pane_seats(&self) -> impl Iterator<Item = (u64, Seat)> {
        (self.projects.iter())
            .flat_map(|project| &project.branches)
            .flat_map(|unit| {
                let seat = unit.seat();
                (unit.tabs().iter().flat_map(Tab::chat_panes))
                    .map(move |(pane, _)| (pane, seat.clone()))
            })
    }

    /// The host of the checkout pane `pane` is on.
    pub fn host_of_pane(&self, pane: u64) -> Option<HostId> {
        (self.projects.iter())
            .flat_map(|project| &project.branches)
            .find(|unit| unit.tabs().iter().any(|tab| tab.panes().iter().any(|p| p.id == pane)))
            .map(|unit| unit.host)
    }

    /// The pane that shows `host`'s thread `id`, and where it is, as `(project, branch, tab)`.
    pub fn find_chat_pane(
        &self,
        host: HostId,
        id: &ThreadId,
    ) -> Option<((usize, usize, usize), u64)> {
        let units = (self.projects.iter().enumerate()).flat_map(|(at, project)| {
            (project.branches.iter().enumerate()).map(move |(branch, unit)| (at, branch, unit))
        });
        (units.filter(|(_, _, unit)| unit.host == host)).find_map(|(at, branch, unit)| {
            unit.tabs().iter().enumerate().find_map(|(tab, shown)| {
                let pane = shown.panes().into_iter().find(|pane| pane.chat() == Some(id))?;
                Some(((at, branch, tab), pane.id))
            })
        })
    }

    /// Pane `pane` shows thread `id` from now on.
    pub fn set_chat(&mut self, pane: u64, id: ThreadId) {
        if let Some(chat) = self.chat_pane_mut(pane) {
            chat.thread = Some(id);
        }
    }

    /// Pane `pane` runs on `provider` from now on, returning whether its provider changed.
    pub fn set_chat_provider(&mut self, pane: u64, provider: &str) -> bool {
        if let Some(chat) = self.chat_pane_mut(pane)
            && chat.provider != provider
        {
            provider.clone_into(&mut chat.provider);
            return true;
        }
        false
    }

    /// Updates every chat pane of `host`'s checkouts that shows a thread, its title and provider,
    /// in one pass from `summary_of`.
    pub fn sync_chats<'a>(
        &mut self,
        host: HostId,
        summary_of: impl Fn(&ThreadId) -> Option<(&'a str, &'a str)>,
    ) {
        let panes = (self.units_mut())
            .filter(|unit| unit.host == host)
            .flat_map(|unit| unit.tabs_mut().iter_mut().flat_map(Tab::panes_mut));
        for pane in panes {
            let Content::Chat(chat) = &mut pane.content else {
                continue;
            };
            let Some((title, provider)) = chat.thread.as_ref().and_then(&summary_of) else {
                continue;
            };
            if !title.is_empty() && title != pane.title.as_ref() {
                pane.title = title.to_owned().into();
            }
            if chat.provider != provider {
                provider.clone_into(&mut chat.provider);
            }
        }
    }

    /// Takes away the panes showing `host`'s thread `id`, out of their splits or with their tabs,
    /// but for those of a worktree under way to another host: its host hands its chats to that
    /// one, and forgets them as the move ends (`docs/hosts.md` 4.3), which the window may hear
    /// before the host they went to lists the worktree.
    pub fn close_chat_panes(&mut self, host: HostId, id: &ThreadId) {
        let on = |unit: &&mut BranchUnit| unit.host == host && !unit.is_under_way();
        for unit in self.units_mut().filter(on) {
            let panes: Vec<u64> = (unit.tabs().iter().flat_map(Tab::panes))
                .filter(|pane| pane.chat() == Some(id))
                .map(|pane| pane.id)
                .collect();
            for pane in panes {
                unit.close_pane(pane);
            }
        }
    }

    /// Names each chat pane what `title_of` says its thread is called, if anything.
    #[cfg(test)]
    pub fn retitle_chats<'a>(&mut self, title_of: impl Fn(&ThreadId) -> Option<&'a str>) {
        for pane in self.panes_mut() {
            let title = pane.chat().and_then(&title_of);
            if let Some(title) = title.filter(|title| *title != pane.title.as_ref()) {
                pane.title = title.to_owned().into();
            }
        }
    }

    fn chat_pane_mut(&mut self, pane: u64) -> Option<&mut ChatPane> {
        let shown = self.units_mut().find_map(|unit| unit.pane_mut(pane))?;
        match &mut shown.content {
            Content::Chat(chat) => Some(chat),
            _ => None,
        }
    }

    #[cfg(test)]
    fn panes_mut(&mut self) -> impl Iterator<Item = &mut Pane> {
        self.units_mut()
            .flat_map(|unit| unit.tabs_mut().iter_mut().flat_map(Tab::panes_mut))
    }

    fn units_mut(&mut self) -> impl Iterator<Item = &mut BranchUnit> {
        self.projects
            .iter_mut()
            .flat_map(|project| &mut project.branches)
    }
}

#[cfg(test)]
mod tests {
    use koyo_agent::ids::ThreadId;

    use crate::model::Win;
    use crate::model::{NewPane, Tab, Workspace};
    use crate::place::Seat;

    /// One project with its main checkout, shown, with no tabs.
    fn workspace() -> Workspace {
        crate::model::tests::workspace(&[])
    }

    fn thread(id: &str) -> ThreadId {
        ThreadId(id.into())
    }

    fn shown(workspace: &Workspace) -> Vec<Option<&ThreadId>> {
        workspace.chat_panes().map(|(_, _, thread)| thread).collect()
    }

    #[test]
    fn a_chat_tab_goes_on_its_checkout_unshown_and_only_on_one_that_is_listed() {
        let mut workspace = workspace();
        workspace.new_tab(Win::Main, NewPane::Chat);
        assert!(
            workspace
                .add_chat_tab(&Seat::here("/src/app"), thread("t"), "claude", false)
                .is_some()
        );
        let unit = workspace.branch(Win::Main).unwrap();
        assert_eq!(unit.tabs().len(), 2);
        assert_eq!(unit.shown(Win::Main), Some(0));
        assert_eq!(unit.tabs()[1].first().chat(), Some(&thread("t")));
        assert!(
            workspace
                .add_chat_tab(&Seat::here("/src/gone"), thread("u"), "claude", false)
                .is_none()
        );
    }

    #[test]
    fn a_new_chat_has_no_thread_until_it_is_given_one() {
        let mut workspace = workspace();
        workspace.new_tab(Win::Main, NewPane::Chat);
        let (pane, _, _) = workspace.chat_panes().next().unwrap();
        assert_eq!(shown(&workspace), [None]);
        workspace.set_chat(pane, thread("t"));
        assert_eq!(shown(&workspace), [Some(&thread("t"))]);
    }

    #[test]
    fn a_chat_is_found_in_a_split_and_its_panes_go_with_it() {
        let mut workspace = workspace();
        workspace.add_chat_tab(&Seat::here("/src/app"), thread("t"), "claude", false);
        let terminal = crate::test_support::terminal_pane("term_1");
        let unit = workspace.branch_mut(Win::Main).unwrap();
        let Some(Tab::Single(chat)) = unit.close(0) else {
            panic!("the chat's tab is one pane");
        };
        unit.push(
            Tab::beside(Tab::Single(terminal.clone()), Tab::Single(chat)),
            Win::Main,
        );
        assert_eq!(shown(&workspace), [Some(&thread("t"))]);
        let title = |workspace: &Workspace| {
            let panes = workspace.branch(Win::Main).unwrap().tabs()[0].panes();
            panes
                .iter()
                .find(|pane| pane.chat().is_some())
                .unwrap()
                .title
                .clone()
        };
        workspace.retitle_chats(|_| Some("How"));
        assert_eq!(title(&workspace), "How");
        workspace.retitle_chats(|_| None);
        assert_eq!(title(&workspace), "How");
        workspace.close_chat_panes(crate::place::HostId::This, &thread("t"));
        assert!(shown(&workspace).is_empty());
        let unit = workspace.branch(Win::Main).unwrap();
        assert_eq!(unit.tabs()[0].first().id, terminal.id);
    }
}
