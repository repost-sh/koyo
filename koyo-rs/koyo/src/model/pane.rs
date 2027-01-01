//! A pane: what one side of a tab shows (`Content`), and the questions asked of any pane about
//! what only some kinds have, each `None` for the others.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use gpui_kit::{AnyView, App, Entity, Image, SharedString};
use koyo_agent::ids::ThreadId;
use koyo_term_control::CliChat;

use super::content::{CliChatPane, Content, Device, ViewerFile};
use super::page::Browser;
use super::terminal_group::TerminalGroup;
use super::{NewPane, PaneKind, TermRef};
use crate::browser::BrowserView;
use crate::browser::profiles::By;
use crate::devices::DeviceView;
use crate::browser::EditorView;
use crate::providers;
use crate::files::ViewerPane;

/// Ids for panes, never reused while the app runs.
static NEXT_PANE: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Debug)]
pub struct Pane {
    /// Which pane this is, wherever it moves.
    pub id: u64,
    pub title: SharedString,
    /// The workspace's turn when its tab was last shown, later turns higher: ⌃⇥ lists the
    /// latest first.
    pub shown_at: u64,
    /// When the person was last in it, later higher, and 0 until they have been
    /// (`Workspace::enter_pane`): of a tab's panes, the one they're in (`Tab::current`).
    pub entered_at: u64,
    pub content: Content,
}

impl Pane {
    /// An empty pane of `kind`, titled as a new tab of it: none of a terminal, which only the
    /// terminal opened for it gives (`Content::empty`).
    pub fn new(kind: NewPane) -> Option<Self> {
        Content::empty(kind).map(Pane::of)
    }

    /// A new unsent chat pane configured for `provider`.
    pub fn new_chat(provider: &str) -> Self {
        Pane::of(Content::Chat(super::ChatPane::new(provider)))
    }

    /// A pane showing `content`, titled as a new tab of its kind: `Pane { title, ..Pane::of(..) }`
    /// titles it otherwise.
    pub(crate) fn of(content: Content) -> Self {
        Pane {
            id: NEXT_PANE.fetch_add(1, Ordering::Relaxed),
            title: content.kind().new_tab_title().into(),
            shown_at: 0,
            entered_at: 0,
            content,
        }
    }

    /// What it shows: a chat, a terminal, a page, the Editor, a file shown as what it is, the
    /// agent desktop or a device.
    pub fn kind(&self) -> PaneKind {
        self.content.kind()
    }

    /// The terminals the pane holds: a terminal pane's, a terminal group's, or the one a chat's
    /// CLI runs in once it's open.
    pub fn terminals(&self) -> impl Iterator<Item = &TermRef> + '_ {
        let chat = self.cli_chat().and_then(|chat| chat.terminal.as_ref());
        self.shells().chain(chat)
    }

    /// The shells and programs the person runs that the pane holds: a terminal pane's, or a
    /// terminal group's, never a chat's CLI.
    pub fn shells(&self) -> impl Iterator<Item = &TermRef> + '_ {
        let alone = match &self.content {
            Content::Terminal(terminal) => Some(terminal),
            _ => None,
        };
        let grouped = self
            .terminal_group()
            .into_iter()
            .flat_map(TerminalGroup::held);
        alone.into_iter().chain(grouped)
    }

    /// Whether the pane holds `terminal`, shown or not.
    pub fn holds_terminal(&self, terminal: &TermRef) -> bool {
        self.terminals().any(|held| held == terminal)
    }

    /// The terminal the pane draws now: a terminal pane's, the one a terminal group shows, or
    /// the one a chat's CLI runs in once it's open.
    pub fn drawn_terminal(&self) -> Option<&TermRef> {
        match &self.content {
            Content::Terminal(terminal) => Some(terminal),
            Content::TerminalGroup(group) => Some(&group.shown().terminal),
            Content::CliChat(chat) => chat.terminal.as_ref(),
            _ => None,
        }
    }

    /// The shell or program the pane draws now: a terminal pane's, or the one a terminal group
    /// shows, never a chat's CLI.
    pub fn drawn_shell(&self) -> Option<&TermRef> {
        match &self.content {
            Content::CliChat(_) => None,
            _ => self.drawn_terminal(),
        }
    }

    /// A terminal group's terminals, when the pane is one.
    pub fn terminal_group(&self) -> Option<&TerminalGroup> {
        match &self.content {
            Content::TerminalGroup(group) => Some(group),
            _ => None,
        }
    }

    /// A terminal group's terminals, when the pane is one, to change.
    pub fn terminal_group_mut(&mut self) -> Option<&mut TerminalGroup> {
        match &mut self.content {
            Content::TerminalGroup(group) => Some(group),
            _ => None,
        }
    }

    /// The chat a pane runs in its provider's own CLI, with the terminal that draws it.
    pub fn cli_chat(&self) -> Option<&CliChatPane> {
        match &self.content {
            Content::CliChat(chat) => Some(chat),
            _ => None,
        }
    }

    /// Whether it's a chat the agent host runs, shown in Koyo's chat view.
    pub fn is_hosted_chat(&self) -> bool {
        matches!(self.content, Content::Chat(_))
    }

    /// A chat in `chat`'s provider's own CLI, drawn by `terminal` once it's open, titled after
    /// the provider until its CLI titles it.
    pub fn of_cli_chat(chat: CliChat, terminal: Option<TermRef>) -> Self {
        Pane {
            title: providers::display_name(&chat.provider).into(),
            ..Pane::of(Content::CliChat(CliChatPane { chat, terminal }))
        }
    }

    /// The thread a chat pane shows: a new chat has none until its first send.
    pub fn chat(&self) -> Option<&ThreadId> {
        match &self.content {
            Content::Chat(chat) => chat.thread.as_ref(),
            _ => None,
        }
    }

    /// A device's pane showing `view`, titled as the view calls itself: the device's name, or
    /// the picker's while no device is chosen.
    pub fn device(view: Entity<DeviceView>, cx: &App) -> Self {
        Pane {
            title: view.read(cx).title().into(),
            ..Pane::of(Content::Device(Device::Made(view)))
        }
    }

    /// A device's view, in a pane of that kind once it's made.
    pub fn device_view(&self) -> Option<&Entity<DeviceView>> {
        match &self.content {
            Content::Device(device) => device.view(),
            _ => None,
        }
    }

    /// What the pane's content adds to its header: a device's standing and buttons, as its
    /// view says.
    pub fn bar(&self, cx: &App) -> Option<AnyView> {
        self.device_view()?.read(cx).bar()
    }

    /// A browser pane showing `view`, titled as the view calls itself, an agent's when its
    /// page is.
    pub fn browser(view: Entity<BrowserView>, cx: &App) -> Self {
        Pane {
            title: view.read(cx).title().into(),
            ..Pane::of(Content::Browser(Browser::made(view, cx)))
        }
    }

    fn page(&self) -> Option<&Browser> {
        match &self.content {
            Content::Browser(browser) => Some(browser),
            _ => None,
        }
    }

    /// Who opened a browser pane's page: an agent, when it's an agent's; every other pane is
    /// the person's.
    pub fn by(&self) -> By {
        self.page().map_or(By::Person, |browser| browser.by)
    }

    /// The page a browser pane shows, once it's made.
    pub fn view(&self) -> Option<&Entity<BrowserView>> {
        self.page()?.view()
    }

    /// The page in the pane, once there is one: a browser pane's, or the one the Editor's
    /// workbench is in. It has the keyboard when the pane has it, and it's asked whether the
    /// person may leave it before the pane closes.
    pub fn page_within<'a>(&'a self, cx: &'a App) -> Option<&'a Entity<BrowserView>> {
        self.view().or_else(|| self.editor()?.read(cx).page())
    }

    /// The page the window's own controls act on for a browser pane: its own, or the one its
    /// `DevTools` inspect (`Shared::shown_page`).
    pub fn steered_page(&self) -> Option<&Entity<BrowserView>> {
        self.page()?.steered_page()
    }

    /// A browser pane's title, address and icon follow its page's (`BrowserEvent::Changed`):
    /// whether any of them changed.
    pub fn follow_page(&mut self, cx: &App) -> bool {
        match &mut self.content {
            Content::Browser(browser) => browser.follow(&mut self.title, cx),
            _ => false,
        }
    }

    /// The address a browser pane with no view opens once its tab is shown.
    pub fn unloaded_address(&self) -> Option<&str> {
        self.page()?.unloaded_address()
    }

    /// The history around a browser pane's page and its scroll, as the window keeps them;
    /// none for another kind.
    pub fn session(&self, cx: &App) -> koyo_browser_ipc::Session {
        self.page().map(|page| page.session(cx)).unwrap_or_default()
    }

    /// The address a browser pane shows, or opens once its tab is shown; `None` for another
    /// kind.
    pub fn address(&self) -> Option<&str> {
        self.page()?.address()
    }

    /// Whether it's a browser pane showing another page's `DevTools`.
    pub fn is_inspector(&self) -> bool {
        self.page().is_some_and(Browser::is_inspector)
    }

    /// The image a pane's tab shows for its icon: a browser pane's site's, its page's or the
    /// one kept for its address while it has no view; a chat's, its provider's icon; the
    /// Editor's, the mark of the open-source VS Code it is.
    pub fn favicon(&self) -> Option<Arc<Image>> {
        self.favicon_on(false)
    }

    /// The same icon as [`Self::favicon`], with `SpaceXSI`'s mark in the fill `dark` asks for.
    pub fn favicon_on(&self, dark: bool) -> Option<Arc<Image>> {
        match &self.content {
            Content::Browser(browser) => browser.favicon(),
            Content::Chat(chat) => Some(providers::favicon(&chat.provider, dark)),
            Content::CliChat(pane) => Some(providers::favicon(&pane.chat.provider, dark)),
            Content::Editor(_) => Some(crate::browser::editor::mark()),
            Content::Terminal(_)
            | Content::TerminalGroup(_)
            | Content::Viewer(_)
            | Content::Desktop(_)
            | Content::Device(_)
            | Content::Launcher => None,
        }
    }

    /// The Editor's view, once it has one.
    pub fn editor(&self) -> Option<&Entity<EditorView>> {
        match &self.content {
            Content::Editor(view) => view.as_ref(),
            _ => None,
        }
    }

    /// A viewer's pane showing `pane`'s file, titled with its name.
    pub fn of_viewer(pane: Entity<ViewerPane>, cx: &App) -> Self {
        Pane {
            title: pane.read(cx).name().into(),
            ..Pane::of(Content::Viewer(ViewerFile::Open(pane)))
        }
    }

    /// A viewer's pane that opens the file at `path` once its tab is shown, titled with its
    /// name as it will be then.
    pub fn of_unopened_viewer(path: PathBuf) -> Self {
        Pane {
            title: ViewerPane::name_of(&path).into(),
            ..Pane::of(Content::Viewer(ViewerFile::Unopened(path)))
        }
    }

    /// The pane showing a picture, a drawing or a PDF, once the shell has opened it.
    pub fn viewer(&self) -> Option<&Entity<ViewerPane>> {
        match &self.content {
            Content::Viewer(ViewerFile::Open(pane)) => Some(pane),
            _ => None,
        }
    }

    /// The file a viewer's pane shows, open or not; `None` for another kind.
    pub fn viewed(&self, cx: &App) -> Option<PathBuf> {
        match &self.content {
            Content::Viewer(file) => Some(file.path(cx)),
            _ => None,
        }
    }
}
