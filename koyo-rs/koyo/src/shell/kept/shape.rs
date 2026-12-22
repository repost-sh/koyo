//! A checkout's tabs as the window keeps them (`docs/browser.md` 2): each tab a pane or a
//! split of two, and each pane a reference to what it showed, which outlives the window: a
//! page's address, a terminal's handle in the daemon, a chat's thread in the host, the
//! checkout's Editor, or a viewer's file's path. And both ways between them and the tabs: what
//! a tab is kept as, and the tab a kept one comes back as.

use std::path::PathBuf;

use gpui_kit::{App, Context};
use koyo_agent::ids::ThreadId;
use koyo_browser_ipc::Session;
use koyo_term_control::{CliChat, Handle};
use serde::{Deserialize, Serialize};

use crate::browser;
use crate::browser::profiles::By;
use crate::model::{
    ChatPane, Content, Grouped, Pane, Split, SplitAxis, Tab, TermRef, TerminalGroup,
};
use crate::place::HostId;
use crate::providers;
use crate::shell::Shared;

/// What a pane showed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum KeptPane {
    /// A page, at the address it showed, titled as it was until it says otherwise, and
    /// whether it's an agent's (`Pane::by`), said only when it is: one kept before that was
    /// kept is the person's. A new tab's start page has no address.
    Page {
        url: String,
        #[serde(default)]
        title: String,
        #[serde(
            default,
            rename = "byAgent",
            skip_serializing_if = "std::ops::Not::not"
        )]
        by_agent: bool,
        /// The pages back and forward of it, and where it was scrolled: kept so it comes back
        /// with them, as a browser's tab does (`docs/browser.md` 7).
        #[serde(default, skip_serializing_if = "Session::is_empty")]
        session: Session,
    },
    /// A terminal the daemon runs, out of its worktree's terminal group in a pane of its own.
    Terminal(KeptTerminal),
    /// A worktree's terminal group: the terminals the daemon runs, in its order, and the place
    /// of the one it showed.
    TerminalGroup {
        terminals: Vec<KeptTerminal>,
        #[serde(default)]
        shown: usize,
    },
    /// A chat, by its thread, titled as it was until the host says, and its provider when not
    /// Claude (older files omit it and default to Claude).
    Chat {
        thread: ThreadId,
        #[serde(default)]
        title: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        provider: Option<String>,
    },
    /// A chat with nothing sent yet: its draft is its folder's (`chat/drafts.rs`).
    NewChat,
    /// A chat in its provider's own CLI, titled as it was, with the terminal that drew it
    /// while the daemon ran one.
    CliChat {
        chat: CliChat,
        #[serde(default)]
        title: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        terminal: Option<Handle>,
    },
    /// The checkout's Editor, on the checkout's folder.
    Editor,
    /// A picture, a drawing or a PDF, by its path.
    Viewer {
        path: PathBuf,
    },
    /// A device, by its id: brought back not running, a simulator being gigabytes.
    Device {
        udid: String,
        name: String,
        #[serde(default)]
        ipad: bool,
        /// A real device by cable; else a simulator of Koyo's set.
        #[serde(default)]
        phone: bool,
    },
    /// A kind another build keeps, which this one brings nothing back for.
    #[serde(other)]
    Unknown,
}

/// A terminal the daemon runs, by its handle. What it's called is its daemon's to say, as its
/// host's list does once it lands: what the files before kept of it besides, the title or the
/// name its tab had, is read as nothing, and isn't written again.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeptTerminal {
    pub handle: Handle,
}

/// A tab: a pane, or a split of two.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum KeptTree {
    Split {
        /// `row` side by side, `column` one over the other.
        axis: SplitAxis,
        /// The first side's share of the room.
        ratio: f32,
        first: Box<KeptTree>,
        second: Box<KeptTree>,
    },
    Pane(KeptPane),
}

/// `terminal` as the window keeps it.
fn kept_terminal(terminal: &TermRef) -> KeptTerminal {
    KeptTerminal {
        handle: terminal.handle.clone(),
    }
}

impl Shared {
    /// `tab` as it's kept: a split one of whose sides isn't kept is its other side.
    pub(super) fn kept_tree(&self, tab: &Tab, cx: &App) -> Option<KeptTree> {
        match tab {
            Tab::Single(pane) => self.kept_pane(pane, cx).map(KeptTree::Pane),
            Tab::Split(split) => {
                let first = self.kept_tree(&split.first, cx);
                let second = self.kept_tree(&split.second, cx);
                match (first, second) {
                    (Some(first), Some(second)) => Some(KeptTree::Split {
                        axis: split.axis,
                        ratio: split.ratio,
                        first: Box::new(first),
                        second: Box::new(second),
                    }),
                    (side, None) | (None, side) => side,
                }
            }
        }
    }

    /// `pane` as it's kept. Not a page's `DevTools`, which are of a page that isn't made yet
    /// when the window comes back.
    fn kept_pane(&self, pane: &Pane, cx: &App) -> Option<KeptPane> {
        match &pane.content {
            Content::Browser(browser) if browser.is_inspector() => None,
            Content::Browser(browser) => Some(KeptPane::Page {
                url: browser.address()?.to_owned(),
                title: pane.title.to_string(),
                by_agent: browser.by == By::Agent,
                session: browser.session(cx),
            }),
            Content::Terminal(terminal) => Some(KeptPane::Terminal(kept_terminal(terminal))),
            Content::TerminalGroup(group) => {
                let terminals = group.held().map(kept_terminal).collect();
                let shown = group
                    .held()
                    .position(|held| *held == group.shown().terminal);
                Some(KeptPane::TerminalGroup {
                    terminals,
                    shown: shown.unwrap_or(0),
                })
            }
            Content::CliChat(cli) => Some(KeptPane::CliChat {
                chat: cli.chat.clone(),
                title: pane.title.to_string(),
                terminal: cli.terminal.as_ref().map(|terminal| terminal.handle.clone()),
            }),
            Content::Chat(chat) => Some(match &chat.thread {
                Some(thread) => KeptPane::Chat {
                    thread: thread.clone(),
                    title: pane.title.to_string(),
                    provider: (chat.provider != providers::CLAUDE)
                        .then(|| chat.provider.clone()),
                },
                None => KeptPane::NewChat,
            }),
            Content::Editor(_) => Some(KeptPane::Editor),
            Content::Viewer(file) => Some(KeptPane::Viewer { path: file.path(cx) }),
            Content::Desktop(_) | Content::Launcher => None,
            Content::Device(device) => {
                let chosen = device.chosen(cx)?;
                Some(KeptPane::Device {
                    udid: chosen.udid,
                    name: chosen.name,
                    ipad: chosen.ipad,
                    phone: chosen.phone,
                })
            }
        }
    }

    /// The terminal `kept` comes back as on `host`, once the host's list says it still runs,
    /// called what its daemon calls it.
    fn terminal_of_kept(&mut self, kept: &KeptTerminal, host: HostId) -> Grouped {
        let terminal = self.terminals.bring_back(host, kept.handle.clone());
        Grouped {
            title: self.terminal_title(&terminal),
            terminal,
        }
    }

    /// The tab `tree` comes back as on `host`'s checkout, if anything of it does: a split one of
    /// whose sides doesn't come back is its other side.
    pub(super) fn tab_of_kept(
        &mut self,
        tree: &KeptTree,
        host: HostId,
        cx: &mut Context<Self>,
    ) -> Option<Tab> {
        match tree {
            KeptTree::Pane(pane) => self.pane_of_kept(pane, host, cx).map(Tab::Single),
            KeptTree::Split {
                axis,
                ratio,
                first,
                second,
            } => {
                let first = self.tab_of_kept(first, host, cx);
                let second = self.tab_of_kept(second, host, cx);
                match (first, second) {
                    (Some(first), Some(second)) => Some(Tab::Split(Box::new(Split {
                        axis: *axis,
                        first,
                        second,
                        ratio: *ratio,
                    }))),
                    (side, None) | (None, side) => side,
                }
            }
        }
    }

    /// The pane `kept` comes back as, showing what it showed once its tab is shown: a page
    /// that opens its address then, a terminal, a chat and the Editor whose views are made
    /// then, a viewer's file opened then. Not a file that's gone; a terminal that ended or a chat
    /// deleted goes once the daemon or the host says so.
    fn pane_of_kept(
        &mut self,
        kept: &KeptPane,
        host: HostId,
        cx: &mut Context<Self>,
    ) -> Option<Pane> {
        match kept {
            KeptPane::Page {
                url,
                title,
                by_agent,
                session,
            } => {
                let by = if *by_agent { By::Agent } else { By::Person };
                Some(browser::page_brought_back(url, title, by, session.clone(), cx))
            }
            KeptPane::Terminal(kept) => Some(self.terminal_of_kept(kept, host).into()),
            KeptPane::TerminalGroup { terminals, shown } => {
                let terminals = (terminals.iter())
                    .map(|kept| self.terminal_of_kept(kept, host))
                    .collect();
                let group = TerminalGroup::kept(terminals, *shown)?;
                Some(Pane::of(Content::TerminalGroup(group)))
            }
            KeptPane::Chat {
                thread,
                title,
                provider,
            } => {
                self.chat_tabs.bring_back(host, thread);
                let provider = provider.as_deref().unwrap_or(providers::CLAUDE);
                let mut pane = Pane::of(Content::Chat(ChatPane::of(thread.clone(), provider)));
                if !title.is_empty() {
                    pane.title = title.clone().into();
                }
                Some(pane)
            }
            KeptPane::NewChat => Some(self.chat_pane(cx)),
            KeptPane::CliChat {
                chat,
                title,
                terminal,
            } => {
                let terminal = (terminal.as_ref())
                    .map(|handle| self.terminals.bring_back(host, handle.clone()));
                self.chat_tabs.bring_back_cli(host, &chat.id);
                let mut pane = Pane::of_cli_chat(chat.clone(), terminal);
                if !title.is_empty() {
                    pane.title = title.clone().into();
                }
                Some(pane)
            }
            KeptPane::Editor => Some(Pane::of(Content::Editor(None))),
            KeptPane::Viewer { path } => {
                path.exists().then(|| Pane::of_unopened_viewer(path.clone()))
            }
            KeptPane::Device { udid, name, ipad, phone } => {
                let chosen = crate::devices::Chosen {
                    udid: udid.clone(),
                    name: name.clone(),
                    ipad: *ipad,
                    phone: *phone,
                };
                let view = self.device_view(Some(chosen), cx);
                Some(Pane::device(view, cx))
            }
            KeptPane::Unknown => None,
        }
    }
}
