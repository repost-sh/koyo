//! What a pane shows: each variant holds its own state and nothing else's, and says its kind.
//! A chat is one of two, by what runs it: the agent host, or its provider's own CLI.

use std::path::PathBuf;

use gpui_kit::{App, Entity};
use koyo_agent::ids::ThreadId;
use koyo_term_control::CliChat;

use super::page::Browser;
use super::terminal_group::TerminalGroup;
use super::{NewPane, PaneKind, TermRef};
use crate::agent_desktop::DeskView;
use crate::devices::{Chosen, DeviceView};
use crate::browser::EditorView;
use crate::files::ViewerPane;

/// What a chat pane shows: its thread once its first message is sent, and which provider runs it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChatPane {
    pub thread: Option<ThreadId>,
    pub provider: String,
}

impl ChatPane {
    pub fn new(provider: impl Into<String>) -> Self {
        Self {
            thread: None,
            provider: provider.into(),
        }
    }

    pub fn of(thread: ThreadId, provider: impl Into<String>) -> Self {
        Self {
            thread: Some(thread),
            provider: provider.into(),
        }
    }
}

/// What a chat pane shows when the chat runs in its provider's own CLI: the chat, and the
/// terminal that draws it once it's open, none before (`terminals/chat.rs`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CliChatPane {
    pub chat: CliChat,
    pub terminal: Option<TermRef>,
}

/// What a pane shows.
#[derive(Clone, Debug)]
pub enum Content {
    /// The thread and provider it shows: a new chat has no thread until its first send.
    Chat(ChatPane),
    /// A chat in its provider's own CLI, which a terminal draws.
    CliChat(CliChatPane),
    /// Its terminal: one the person took out of its checkout's terminal group into a tab of its
    /// own.
    Terminal(TermRef),
    /// Its checkout's terminal group: the terminals opened on it, one shown at a time.
    TerminalGroup(TerminalGroup),
    Browser(Browser),
    /// The checkout's Editor (`crate::editor`), its one at most: its view, none until its tab
    /// is shown or something is shown in it.
    Editor(Option<Entity<EditorView>>),
    /// A picture, a drawing or a PDF, shown as what it is.
    Viewer(ViewerFile),
    /// The agent desktop's view (`docs/agent-desktop.md` 9); none until its tab is shown, for
    /// one closed and brought back.
    Desktop(Option<Entity<DeskView>>),
    Device(Device),
    /// The launcher: a new tab, until what's picked in it takes its place.
    Launcher,
}

impl Content {
    /// Which kind of pane shows it.
    pub fn kind(&self) -> PaneKind {
        match self {
            Content::Chat(_) | Content::CliChat(_) => PaneKind::Chat,
            Content::Terminal(_) => PaneKind::Terminal,
            Content::TerminalGroup(_) => PaneKind::TerminalGroup,
            Content::Browser(_) => PaneKind::Browser,
            Content::Editor(_) => PaneKind::Editor,
            Content::Viewer(_) => PaneKind::Viewer,
            Content::Desktop(_) => PaneKind::Desktop,
            Content::Device(_) => PaneKind::Device,
            Content::Launcher => PaneKind::Launcher,
        }
    }

    /// What a new pane of `kind` shows: a chat with no thread, the start page, the desktop or
    /// the device picker with no view yet, or the launcher. None for a terminal: a terminal's
    /// pane shows the terminal opened for it, which comes once its daemon says it's open
    /// (`Shell::open_terminal`).
    pub fn empty(kind: NewPane) -> Option<Self> {
        Some(match kind {
            NewPane::Chat => Content::Chat(ChatPane::new(crate::providers::CLAUDE)),
            NewPane::Terminal => return None,
            NewPane::Browser => Content::Browser(Browser::start()),
            NewPane::Desktop => Content::Desktop(None),
            NewPane::Device => Content::Device(Device::Unmade(None)),
            NewPane::Launcher => Content::Launcher,
        })
    }

    /// Lets go of its views, for a tab kept closed, keeping what makes them again once the tab
    /// is back and shown (`Shell::make_shown`): a page its address, its icon and whose it is, a
    /// viewer its file, a device the device it shows; the Editor and the desktop are made anew.
    /// A chat's CLI ends with its tab (`terminals/chat.rs`): back, it opens its chat again.
    pub(super) fn let_go(&mut self, cx: &App) {
        match self {
            Content::CliChat(chat) => chat.terminal = None,
            Content::Chat(_)
            | Content::Terminal(_)
            | Content::TerminalGroup(_)
            | Content::Launcher => {}
            Content::Browser(browser) => browser.let_go(),
            Content::Editor(view) => *view = None,
            Content::Viewer(file) => *file = ViewerFile::Unopened(file.path(cx)),
            Content::Desktop(view) => *view = None,
            Content::Device(device) => *device = Device::Unmade(device.chosen(cx)),
        }
    }
}

/// The file a viewer's pane shows: open, or, brought back with the window (`docs/browser.md`
/// 4) or with its tab, its path, opened once its tab is shown as a page brought back opens its
/// address then.
#[derive(Clone, Debug)]
pub enum ViewerFile {
    Open(Entity<ViewerPane>),
    Unopened(PathBuf),
}

impl ViewerFile {
    /// The file's path, open or not.
    pub fn path(&self, cx: &App) -> PathBuf {
        match self {
            ViewerFile::Open(pane) => pane.read(cx).path.clone(),
            ViewerFile::Unopened(path) => path.clone(),
        }
    }
}

/// What a device's pane shows (`docs/devices.md`): its view, a device's or the picker's until
/// one is chosen; or, for one closed and brought back, the device it shows once its tab is
/// shown, none for the picker.
#[derive(Clone, Debug)]
pub enum Device {
    Made(Entity<DeviceView>),
    Unmade(Option<Chosen>),
}

impl Device {
    /// Its view, once it's made.
    pub fn view(&self) -> Option<&Entity<DeviceView>> {
        match self {
            Device::Made(view) => Some(view),
            Device::Unmade(_) => None,
        }
    }

    /// The device it shows; none for the picker.
    pub fn chosen(&self, cx: &App) -> Option<Chosen> {
        match self {
            Device::Made(view) => view.read(cx).chosen().cloned(),
            Device::Unmade(chosen) => chosen.clone(),
        }
    }
}
