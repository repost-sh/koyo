//! What goes on in each place that shows chats (`docs/activity.md`): a tab, a checkout, a project,
//! a space, put together from the chats' summaries (`koyo_agent::activity`) and said in signs (`sign.rs`).

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use gpui_kit::{App, Context, Entity};
use koyo_agent::activity::Activity;
use koyo_agent::cli::CliChatSummary;
use koyo_agent::client::ClientError;
use koyo_agent::ids::ThreadId;
use koyo_agent::methods::{Seen, ThreadParams, ThreadsRead};
use koyo_agent::model::ThreadSummary;

use super::spinner;
use super::thread::ChatThread;
use super::{Chats, ChatsEvent, logged};
use crate::model::{CliChatPane, Pane, Project, Tab};
use crate::place::Seat;
use crate::shell::Shared;

impl Chats {
    /// A person's chats, a subagent's not among them, in the checkout at `worktree` if it's given,
    /// latest first.
    pub(crate) fn latest_first(&self, worktree: Option<&Path>) -> Vec<&ThreadSummary> {
        let in_it = |summary: &&ThreadSummary| {
            worktree.is_none_or(|worktree| Path::new(&summary.cwd) == worktree)
        };
        let mut chats: Vec<&ThreadSummary> = self.summaries.values().filter(in_it).collect();
        chats.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
        chats
    }

    /// The summaries changed: what the rows say follows, and whoever shows them hears.
    pub(super) fn summaries_changed(&mut self, cx: &mut Context<Self>) {
        self.checkouts = checkouts(self.summaries.values());
        let hosted = self.summaries.values().any(|summary| summary.work().any());
        let in_clis = self.cli.values().any(|summary| summary.work().any());
        if !hosted && !in_clis {
            spinner::forget(cx);
        }
        cx.emit(ChatsEvent::Summaries);
    }

    /// A person sees thread `id`, or looks away from it, so what it says it has new isn't.
    pub(super) fn saw(&mut self, id: &ThreadId, cx: &mut Context<Self>) {
        logged(self.read(id, cx), "noting a chat was seen", cx);
    }

    /// A person came back to `thread`: it's seen, and its timeline marks what was said since they last
    /// saw it, as its host says when that was.
    pub(super) fn came_back(&mut self, thread: &Entity<ChatThread>, cx: &mut Context<Self>) {
        let id = thread.read(cx).id().clone();
        let read = self.read(&id, cx);
        let thread = thread.downgrade();
        cx.spawn(async move |_, cx| match read.await {
            Ok(seen) => {
                thread.update(cx, |thread, cx| thread.came_back(seen, cx)).ok();
            }
            Err(error) => log::warn!("noting a person came back to a chat: {error}"),
        })
        .detach();
    }

    /// Tells the host thread `id` was read, and what lists it here at once.
    fn read(
        &mut self,
        id: &ThreadId,
        cx: &mut Context<Self>,
    ) -> impl Future<Output = Result<Seen, ClientError>> + Send + 'static + use<> {
        let read = self.ordered::<ThreadsRead>(ThreadParams {
            thread_id: id.clone(),
        });
        if let Some(summary) = self.summaries.get_mut(id).filter(|summary| summary.unread) {
            summary.unread = false;
            self.summaries_changed(cx);
        }
        read
    }
}

/// What a chat's tab and its checkout's row draw of it, which the shell hears of as it changes.
#[derive(PartialEq, Eq)]
pub(super) struct Shown<'a> {
    title: &'a str,
    cwd: &'a str,
    activity: Activity,
    tab_open: bool,
}

impl<'a> Shown<'a> {
    pub(super) fn of(summary: &'a ThreadSummary) -> Self {
        Shown {
            title: &summary.title,
            cwd: &summary.cwd,
            activity: Activity::of(summary),
            tab_open: summary.tab_open,
        }
    }
}

/// What goes on in a checkout's chats.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct CheckoutActivity {
    /// In them all.
    all: Activity,
    /// In those in no tab, which no tab's row says.
    tabless: Activity,
}

/// What goes on in each checkout's chats: those with tabs, and what's left to say of those without.
fn checkouts<'a>(
    summaries: impl Iterator<Item = &'a ThreadSummary>,
) -> HashMap<PathBuf, CheckoutActivity> {
    let mut checkouts: HashMap<PathBuf, CheckoutActivity> = HashMap::new();
    for summary in summaries {
        let activity = Activity::in_checkout(summary);
        if activity == Activity::default() {
            continue;
        }
        let held = checkouts.entry(PathBuf::from(&summary.cwd)).or_default();
        held.all = held.all + activity;
        if !summary.tab_open {
            held.tabless = held.tabless + activity;
        }
    }
    checkouts
}

impl Shared {
    /// What goes on in `tab`, its chats and whether a terminal of its waits for the person.
    pub fn tab_activity(&self, tab: &Tab, cx: &App) -> Activity {
        self.tab_chats_activity(tab, cx).with_waiting(self.tab_terminal_waits(tab))
    }

    /// What goes on in `tab`'s chats, as the host last said: of those it runs, and of those
    /// that run in their provider's own CLI.
    pub fn tab_chats_activity(&self, tab: &Tab, cx: &App) -> Activity {
        let host = self.workspace.host_of_pane(tab.first().id);
        let chats = host.and_then(|host| self.chat_tabs.of(&host)).map(|chats| chats.read(cx));
        (tab.panes().into_iter())
            .filter_map(|pane| match pane.cli_chat() {
                Some(chat) => Some(self.cli_chat_activity(chat, cx)),
                None => chats?.summary(pane.chat()?).map(Activity::of),
            })
            .sum()
    }

    /// What the CLI of `chat` last said of it, for as long as its terminal runs: nothing of a
    /// CLI that ended. Its host's agent host hears it, the host its terminal runs on.
    fn cli_chat_summary<'a>(&self, chat: &CliChatPane, cx: &'a App) -> Option<&'a CliChatSummary> {
        let terminal = chat.terminal.as_ref()?;
        let chats = self.chat_tabs.of(&terminal.host)?.read(cx);
        (chats.cli_summary(&chat.chat.id)).filter(|_| self.terminal_runs(terminal))
    }

    /// What goes on in `chat`, which runs in its provider's own CLI.
    pub fn cli_chat_activity(&self, chat: &CliChatPane, cx: &App) -> Activity {
        (self.cli_chat_summary(chat, cx)).map_or_else(Activity::default, Activity::of_cli)
    }

    /// The titles of the chats at work that closing `panes` stops, sorted: the host's that no
    /// other pane shows, and those that run in their provider's own CLI.
    pub(crate) fn chats_closing_stops(&self, panes: &[&Pane], cx: &App) -> Vec<String> {
        let at_work = |pane: &&&Pane| {
            (pane.cli_chat())
                .and_then(|chat| self.cli_chat_summary(chat, cx))
                .is_some_and(CliChatSummary::at_work)
        };
        let mut titles = self.chat_tabs.closing_stops(&self.workspace, panes, cx);
        titles.extend(panes.iter().filter(at_work).map(|pane| pane.title.to_string()));
        titles.sort();
        titles
    }

    /// What goes on in the checkout `worktree`, as its row says, and how many of its terminals
    /// wait for the person, as its row counts them. With its tabs `listed` under it, what they
    /// show is theirs to say, and the row says what they don't: a chat in no tab. The chats and
    /// the terminals are those of the checkout's host.
    pub fn checkout_status(
        &self,
        worktree: &Seat,
        listed: bool,
        cx: &App,
    ) -> (Activity, usize) {
        let chats = (self.chat_tabs.of(&worktree.host))
            .and_then(|chats| chats.read(cx).checkouts.get(&worktree.path).copied())
            .unwrap_or_default();
        if listed {
            return (chats.tabless, 0);
        }
        let in_clis: Activity = (self.workspace.cli_chats_on(worktree))
            .map(|chat| self.cli_chat_activity(chat, cx))
            .sum();
        let waiting = self.terminals_needing_input(worktree);
        ((chats.all + in_clis).with_waiting(waiting > 0), waiting)
    }

    /// What goes on in the checkout `worktree`, all of it.
    pub fn checkout_activity(&self, worktree: &Seat, cx: &App) -> Activity {
        self.checkout_status(worktree, false, cx).0
    }

    /// What goes on in `project`, in all its checkouts: what its row says, and, with its space's
    /// other projects, its space's mark while the space isn't shown.
    pub fn project_activity(&self, project: &Project, cx: &App) -> Activity {
        (project.branches.iter())
            .map(|unit| self.checkout_activity(&unit.seat(), cx))
            .sum()
    }
}

#[cfg(any(test, feature = "visual-check"))]
impl Chats {
    /// Takes `summaries` in as the host would say them.
    pub(crate) fn hear_summaries(&mut self, summaries: Vec<ThreadSummary>, cx: &mut Context<Self>) {
        let said = summaries.into_iter().map(|summary| {
            koyo_agent::session::Notice::Event(Box::new(koyo_agent::events::Event::ThreadSummary(
                summary,
            )))
        });
        self.take_in(said.collect(), cx);
    }

    /// Takes `summaries` in as the host's list of its chats, which a connection starts with.
    #[cfg(test)]
    pub(crate) fn hear_list(&mut self, summaries: Vec<ThreadSummary>, cx: &mut Context<Self>) {
        self.listed(Ok(summaries), cx);
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use koyo_agent::activity::Attention;
    use koyo_agent::model::{Beside, Status, ThreadSummary};
    use koyo_agent::work::Work;

    use super::{CheckoutActivity, checkouts};
    use crate::chat::tests::summary as tests_summary;

    fn chat(cwd: &str, status: Status, unread: bool, tab_open: bool) -> ThreadSummary {
        ThreadSummary {
            status,
            unread,
            ..tests_summary("0001", cwd.as_ref(), "A chat", tab_open)
        }
    }

    #[test]
    fn a_checkout_says_all_its_chats_and_a_closed_ones_work_alone() {
        let chats = [
            chat("/work", Status::Working, false, true),
            chat("/work", Status::Failed, true, true),
            chat("/closed", Status::Idle, true, false),
            chat("/busy", Status::Working, true, false),
            ThreadSummary {
                beside: Beside {
                    subagents: 0,
                    tasks: 1,
                },
                ..chat("/watched", Status::Idle, true, false)
            },
        ];
        let checkouts = checkouts(chats.iter());
        let of = |checkout: &str| checkouts.get(Path::new(checkout)).copied();
        let turn = Work {
            turn: true,
            ..Work::default()
        };
        let work = of("/work").expect("a working checkout");
        assert_eq!(work.all.work, turn);
        assert_eq!(work.all.attention, Some(Attention::Failed));
        assert_eq!(work.tabless, CheckoutActivity::default().tabless);
        let busy = of("/busy").expect("a closed chat at work");
        assert_eq!((busy.all.work, busy.all.attention), (turn, None));
        assert_eq!(busy.tabless, busy.all);
        let watched = of("/watched").expect("a closed chat with a Monitor running");
        assert_eq!(watched.tabless.work.beside.tasks, 1);
        assert_eq!(of("/closed"), None);
    }
}
