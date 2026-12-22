//! What the shown tab's panes show but don't have yet, made once the tab is shown and before
//! it's drawn, a launcher pane on a branch with no tab: a terminal's or a chat's view, a
//! launcher, a page at the address it kept, the checkout's Editor, a file a viewer opens as it
//! is on disk, the agent desktop, a device or the picker. A pane brought
//! back with the window, or with its tab by ⌘⇧T (`Content::let_go`), holds what it makes then.

use std::path::PathBuf;

use gpui_kit::{AppContext as _, Context, Window};
use koyo_term_control::CliChat;

use super::{Shared, Shell};
use crate::agent_desktop::DeskView;
use crate::browser::profiles::By;
use crate::devices::Chosen;
use crate::model::{ChatPane, Content, Device, Tab, TermRef, Unloaded, ViewerFile, Win};

/// What the shown tab's panes don't have yet, by their panes' ids; a terminal by its host and its
/// handle.
#[derive(Default)]
struct Unmade {
    terminals: Vec<TermRef>,
    /// The terminals that ended for good, whose panes show a new shell each once it's open.
    renewals: Vec<TermRef>,
    /// The chats in their providers' own CLIs whose terminals aren't open yet.
    cli_chats: Vec<CliChat>,
    /// The chat panes without their views; none when no pane is a chat's.
    chats: Option<Vec<(u64, ChatPane)>>,
    pages: Vec<(u64, Unloaded, By)>,
    editors: Vec<u64>,
    viewers: Vec<(u64, PathBuf)>,
    desktops: Vec<u64>,
    devices: Vec<(u64, Option<Chosen>)>,
    launchers: Vec<u64>,
}

impl Shell {
    /// Makes what the shown tab's panes show but don't have yet, so the panes draw it: as the
    /// shell changes and as it's drawn, and where a pane must have it at once, asked for or
    /// back with ⌘⇧T.
    pub(crate) fn make_shown(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let by = self.win;
        if self.shared.read(cx).lacks_launcher(by) {
            (self.shared).update(cx, |shared, cx| shared.launcher_on_empty_branch(by, cx));
        }
        let unmade = self.shared.read(cx).unmade(by);
        self.make_launchers(unmade.launchers, window, cx);
        for terminal in &unmade.terminals {
            self.terminal_view(terminal, cx);
        }
        if !unmade.renewals.is_empty() {
            (self.shared).update(cx, |shared, cx| shared.renew_terminals(unmade.renewals, cx));
        }
        for chat in &unmade.cli_chats {
            (self.shared).update(cx, |shared, cx| shared.open_chat_terminal(chat, cx));
        }
        if let Some(chats) = unmade.chats {
            self.make_chats(chats, window, cx);
        }
        self.make_pages(unmade.pages, window, cx);
        for id in unmade.editors {
            self.editor_view(id, window, cx);
        }
        if let Some(at) = self.shared.read(cx).workspace.shown_checkout_tab(by) {
            self.reopen_viewers(at, &unmade.viewers, window, cx);
        }
        for id in unmade.desktops {
            let view = cx.new(DeskView::new);
            self.shared.update(cx, |shared, _| {
                let pane = shared.workspace.pane_mut(id);
                if let Some(Content::Desktop(desktop)) = pane.map(|pane| &mut pane.content) {
                    *desktop = Some(view);
                }
            });
        }
        for (id, chosen) in unmade.devices {
            self.shared.update(cx, |shared, cx| {
                let view = shared.device_view(chosen, cx);
                let pane = shared.workspace.pane_mut(id);
                if let Some(Content::Device(device)) = pane.map(|pane| &mut pane.content) {
                    *device = Device::Made(view);
                }
            });
        }
    }
}

impl Shared {
    /// What the shown tab's panes show but don't have yet, each kind saying what it makes.
    fn unmade(&self, by: Win) -> Unmade {
        let mut unmade = Unmade::default();
        for pane in self
            .workspace
            .tab_shown(by)
            .map(Tab::panes)
            .unwrap_or_default()
        {
            let id = pane.id;
            match &pane.content {
                Content::Chat(chat) => {
                    let chats = unmade.chats.get_or_insert_default();
                    if self.chat_tabs.view(id).is_none() {
                        chats.push((id, chat.clone()));
                    }
                }
                Content::Terminal(terminal) => self.unmade_terminal(terminal, true, &mut unmade),
                Content::TerminalGroup(group) => {
                    for held in group.held() {
                        let shown = *held == group.shown().terminal;
                        self.unmade_terminal(held, shown, &mut unmade);
                    }
                }
                Content::CliChat(chat) => match &chat.terminal {
                    Some(terminal) => unmade.terminals.push(terminal.clone()),
                    None => unmade.cli_chats.push(chat.chat.clone()),
                },
                Content::Browser(browser) => {
                    let page = browser.unloaded().map(|page| (id, page.clone(), browser.by));
                    unmade.pages.extend(page);
                }
                Content::Editor(None) => unmade.editors.push(id),
                Content::Viewer(ViewerFile::Unopened(path)) => {
                    unmade.viewers.push((id, path.clone()));
                }
                Content::Desktop(None) => unmade.desktops.push(id),
                Content::Device(Device::Unmade(chosen)) => {
                    unmade.devices.push((id, chosen.clone()));
                }
                Content::Launcher if self.launchers.view(id).is_none() => unmade.launchers.push(id),
                Content::Editor(Some(_))
                | Content::Viewer(ViewerFile::Open(_))
                | Content::Desktop(Some(_))
                | Content::Device(Device::Made(_))
                | Content::Launcher => {}
            }
        }
        unmade
    }

    /// What `terminal`, drawn when `shown`, makes: a new shell, shown or not, when it ended for
    /// good; its view, once it's drawn.
    fn unmade_terminal(&self, terminal: &TermRef, shown: bool, unmade: &mut Unmade) {
        if self.terminals.renews(terminal) {
            unmade.renewals.push(terminal.clone());
        } else if shown {
            unmade.terminals.push(terminal.clone());
        }
    }
}
