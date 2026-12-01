//! Chat panes on the checkouts: each shows a thread by its id once it has one, in a tab of its
//! own or on a side of a split, and stays that thread wherever it moves.

use std::path::Path;

use koyo_agent::protocol::ids::ThreadId;
use koyo_agent::protocol::model::ThreadSummary;

use super::{BranchUnit, ChatPane, Content, Pane, PaneKind, Tab, Workspace};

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
    /// Opens a new unsent chat tab on the selected checkout for `provider`.
    pub fn new_chat_tab(&mut self, provider: &str) {
        self.push_tab(Tab::Single(Pane::new_chat(provider)));
    }

    /// Adds a tab for thread `id` on `provider` on the checkout at `worktree`, shown when
    /// `select`: its pane, unless no such checkout is listed. Its title comes from `sync_chats`.
    pub fn add_chat_tab(
        &mut self,
        worktree: &Path,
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

    /// Every chat pane's id and the thread it shows, if it has one yet, split or not.
    pub fn chat_panes(&self) -> impl Iterator<Item = (u64, Option<&ThreadId>)> {
        (self.projects.iter())
            .flat_map(|project| &project.branches)
            .flat_map(|unit| unit.tabs().iter().flat_map(Tab::chat_panes))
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

    /// Updates every thread-backed chat pane's title and provider in one pass from `summary_of`.
    pub fn sync_chats<'a>(&mut self, summary_of: impl Fn(&ThreadId) -> Option<(&'a str, &'a str)>) {
        for pane in self.panes_mut() {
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

    /// Takes away the panes showing thread `id`, out of their splits or with their tabs.
    pub fn close_chat_panes(&mut self, id: &ThreadId) {
        for unit in self.units_mut() {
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
    use koyo_agent::protocol::ids::ThreadId;
    use koyo_git::{Head, Worktree};

    use crate::model::{Pane, PaneKind, Tab, Workspace};

    /// One project with its main checkout, shown, with no tabs.
    fn workspace() -> Workspace {
        let mut workspace = Workspace::new(&["/src/app".into()]);
        let main = Worktree {
            path: "/src/app".into(),
            head: Head::Branch("main".into()),
            is_main: true,
        };
        workspace.set_worktrees(0, vec![main], &[]);
        workspace.select_worktree(0, "/src/app".as_ref());
        workspace
    }

    fn thread(id: &str) -> ThreadId {
        ThreadId(id.into())
    }

    fn shown(workspace: &Workspace) -> Vec<Option<&ThreadId>> {
        workspace.chat_panes().map(|(_, thread)| thread).collect()
    }

    #[test]
    fn a_chat_tab_goes_on_its_checkout_unshown_and_only_on_one_that_is_listed() {
        let mut workspace = workspace();
        workspace.new_tab(PaneKind::Chat);
        assert!(
            workspace
                .add_chat_tab("/src/app".as_ref(), thread("t"), "claude", false)
                .is_some()
        );
        let unit = workspace.branch().unwrap();
        assert_eq!(unit.tabs().len(), 2);
        assert_eq!(unit.shown(), Some(0));
        assert_eq!(unit.tabs()[1].first().chat(), Some(&thread("t")));
        assert!(
            workspace
                .add_chat_tab("/src/gone".as_ref(), thread("u"), "claude", false)
                .is_none()
        );
    }

    #[test]
    fn a_new_chat_has_no_thread_until_it_is_given_one() {
        let mut workspace = workspace();
        workspace.new_tab(PaneKind::Chat);
        let (pane, _) = workspace.chat_panes().next().unwrap();
        assert_eq!(shown(&workspace), [None]);
        workspace.set_chat(pane, thread("t"));
        assert_eq!(shown(&workspace), [Some(&thread("t"))]);
    }

    #[test]
    fn a_chat_is_found_in_a_split_and_its_panes_go_with_it() {
        let mut workspace = workspace();
        workspace.add_chat_tab("/src/app".as_ref(), thread("t"), "claude", false);
        let terminal = Pane::new(PaneKind::Terminal);
        let unit = workspace.branch_mut().unwrap();
        let Some(Tab::Single(chat)) = unit.close(0) else {
            panic!("the chat's tab is one pane");
        };
        unit.push(Tab::beside(
            Tab::Single(terminal.clone()),
            Tab::Single(chat),
        ));
        assert_eq!(shown(&workspace), [Some(&thread("t"))]);
        let title = |workspace: &Workspace| {
            let panes = workspace.branch().unwrap().tabs()[0].panes();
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
        workspace.close_chat_panes(&thread("t"));
        assert!(shown(&workspace).is_empty());
        let unit = workspace.branch().unwrap();
        assert_eq!(unit.tabs()[0].first().id, terminal.id);
    }
}
