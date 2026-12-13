//! The terminals the tabs show, and only tabs (`docs/terminals.md` 7.1): the app's client of
//! each host's daemon, as the hosts registry gives it (`crate::hosts`), this machine's being the
//! one this install runs as `koyo termd`, and a view per terminal tab, made the first time the tab
//! is drawn so a tab never looked at never attaches. A tab names its host: the same handle on two
//! hosts is two terminals (`docs/remote.md` 6.1). Closing a tab ends its terminal; quitting the
//! app can leave terminals running, and they come back as tabs when it opens again.

use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::path::Path;

use gpui_kit::{
    AnyElement, App, AppContext as _, Context, Entity, InteractiveElement as _, IntoElement as _,
    ParentElement as _, Styled as _, Subscription, Window, div,
};
use koyo_host::daemons::Daemon;
use koyo_term::{LinkTarget, Look, OwnTerminals, Source, TerminalEvent, TerminalView};
use koyo_term_control::{
    CliChat, Handle, NameFrom, Naming, OpenRequest, OwnDaemon, Place, Program, Selector, TermDir,
};

use crate::cli_chat;
use crate::place::{HostId, Seat, WorktreeId};
use crate::settings;
use crate::shell::Shell;
use crate::theme::{self, Palette};

mod beside;
mod chat;
mod follow;
mod gone;
mod header;
mod moved;
mod open;
mod panel;
mod replace;
mod responsive;
mod restore;
mod sight;
pub(crate) mod states;
mod stop;
mod typing;
#[cfg(feature = "visual-check")]
pub mod visual;
mod watch;

pub use responsive::handle_actions;
pub(crate) use stop::close_all;

#[derive(Default)]
pub struct Terminals {
    next: u64,
    /// What each terminal tab shows, and on which host, until its view is made.
    sources: HashMap<u64, Shown>,
    views: HashMap<u64, Made>,
    /// The tabs whose terminals a list given on their host's open connection has yet to say
    /// still run: those the window brought back, and a host's whose connection ended
    /// (`restore.rs`).
    unconfirmed: HashSet<u64>,
    /// Each host's terminals as its daemon says them, and how the window follows them
    /// (`follow.rs`).
    by_host: HashMap<HostId, follow::OfHost>,
    /// The activity panels shown, by terminal tab, and their share of the pane once dragged.
    panels: HashMap<u64, Entity<panel::ActivityPanel>>,
    panel_share: Option<f32>,
    /// What to type into a terminal once the daemon says it's at its prompt, by its tab.
    typing: HashMap<u64, String>,
    /// What a chat was asked as it was opened, by its terminal, until the host that starts
    /// its CLI has heard it (`chat.rs`).
    asked: HashMap<u64, chat::FirstMessage>,
    /// Where each terminal tab's checkout was when last looked at, by its id: one that moved
    /// to another host gets a new shell there (`moved.rs`).
    seats: HashMap<u64, (WorktreeId, Seat)>,
    /// The terminal tabs whose terminals ended as their checkout moved.
    ended_moving: HashSet<u64>,
}

/// What a terminal tab shows, and the host it's on.
#[derive(Clone)]
struct Shown {
    host: HostId,
    source: Source,
}

/// A terminal tab's view once it's made, and responsive mode round it, made with it.
struct Made {
    /// The host whose daemon the view is a client of.
    host: HostId,
    view: Entity<TerminalView>,
    responsive: Entity<responsive::ResponsiveTerminal>,
    /// The look the view was last given, compared here and not in the view: the shell is
    /// drawn again whenever a view it reached into while rendering changes, which a terminal's
    /// does at every frame of output (`budget.rs`).
    look: Look,
    /// Whether the terminal was pinned when the view last said its pin changed: the terminal
    /// bar's toggle shows it, so the shell draws again when it flips.
    pinned: bool,
    /// Whether the view was last told it's in sight (`sight.rs`).
    seen: Cell<bool>,
    _events: Subscription,
}

/// This machine's terminals, which the hosts registry keeps (`crate::hosts`): the daemon in the
/// app's data folder, started when none runs and a request needs it, and its client. Tests start
/// no daemon and read none, as the user's terminals aren't theirs.
pub(crate) fn own_terminals() -> Option<OwnTerminals> {
    let data = settings::data_dir().filter(|_| !cfg!(test))?;
    let daemon = own_daemon(&data)
        .inspect_err(|error| log::error!("no terminal daemon for the terminals: {error}"))
        .ok()?;
    Some(OwnTerminals::new(daemon, env!("CARGO_PKG_VERSION")))
}

/// The terminal daemon of the data folder `data`, as this install runs it
/// (`koyo_host::daemons`), started when none runs.
pub(crate) fn own_daemon(data: &Path) -> std::io::Result<OwnDaemon> {
    let daemon = Daemon::terminal(data)?;
    Ok(OwnDaemon::new(
        TermDir::at(daemon.dir().root()),
        daemon.command(),
    ))
}

/// Binds the terminals' keys; call once when the app starts.
pub fn init(cx: &mut App) {
    beside::init(cx);
}

impl Terminals {
    /// This machine's daemon tells of `record`, as it does of a terminal that opened.
    #[cfg(test)]
    pub(crate) fn heard_of(&mut self, record: &koyo_term_control::TerminalRecord) {
        self.of_mut(HostId::This).states.upsert(record);
    }

    /// `host`'s daemon says `event`.
    #[cfg(test)]
    pub(crate) fn heard_on(&mut self, host: HostId, event: &koyo_term_control::Event) {
        self.of_mut(host).states.apply(event);
    }

    /// The request terminal tab `id` opens its terminal with, until it's known what it shows.
    #[cfg(test)]
    pub(crate) fn asked_open(&self, id: u64) -> Option<&OpenRequest> {
        match &self.sources.get(&id)?.source {
            Source::Open(request) => Some(request),
            Source::Existing { .. } => None,
        }
    }

    /// The terminal tab `id` shows, once it's known.
    fn handle_of(&self, id: u64) -> Option<&Handle> {
        self.kept(id).map(|(handle, ..)| handle)
    }

    /// The host of terminal tab `id`.
    fn host_of(&self, id: u64) -> Option<HostId> {
        self.sources.get(&id).map(|shown| shown.host)
    }

    /// The host of terminal tab `id`, once it's known what it shows.
    pub(crate) fn host_of_tab(&self, id: u64) -> Option<HostId> {
        self.host_of(id)
    }

    /// What terminal tab `id` shows, once it's known: the terminal by its host and its handle.
    fn terminal_of(&self, id: u64) -> Option<(HostId, &Handle)> {
        let shown = self.sources.get(&id)?;
        match &shown.source {
            Source::Existing { handle, .. } => Some((shown.host, handle)),
            Source::Open(_) => None,
        }
    }

    /// The tab that shows terminal `handle` of `host`, if one does.
    fn tab_of(&self, host: HostId, handle: &Handle) -> Option<u64> {
        (self.sources.iter()).find_map(|(id, shown)| match &shown.source {
            Source::Existing { handle: showing, .. } if shown.host == host && showing == handle => {
                Some(*id)
            }
            _ => None,
        })
    }

    fn add(&mut self, host: HostId, source: Source) -> u64 {
        self.next += 1;
        self.sources.insert(self.next, Shown { host, source });
        self.next
    }

    /// How many terminal tabs were given what they show, ever, whether or not the workspace has
    /// them.
    pub(crate) fn added(&self) -> u64 {
        self.next
    }
}

/// The count of a checkout's terminals waiting for the person, beside its name.
pub fn waiting_badge(count: usize, p: Palette) -> gpui_kit::Div {
    div()
        .px_1p5()
        .rounded_full()
        .bg(p.modified.opacity(0.2))
        .text_color(p.modified)
        .text_xs()
        .child(count.to_string())
}

/// What opens the person's shell called `name` in the checkout at `worktree`, or runs it again
/// when it ended: the host's login shell.
fn open_request(worktree: &Path, name: String) -> OpenRequest {
    OpenRequest {
        respawn: true,
        ..OpenRequest::new(
            Place::worktree(Selector::Path(worktree.to_path_buf())),
            Naming::Exactly(name),
            Program::Shell,
        )
    }
}

/// What opens a new shell in the checkout at `worktree` for a tab whose terminal, called `name`,
/// ended: called so when the terminal was given the name (`open_request`); else named after the
/// shell that runs there, as its name was made from the one that ran (`docs/hosts.md` H2).
fn new_shell(worktree: &Path, name: String, name_from: NameFrom) -> OpenRequest {
    match name_from {
        NameFrom::Given => open_request(worktree, name),
        NameFrom::Made => OpenRequest::new(
            Place::worktree(Selector::Path(worktree.to_path_buf())),
            Naming::Shell,
            Program::Shell,
        ),
    }
}

impl Shell {
    /// The view for terminal tab `id`, made now if it hasn't been.
    pub fn terminal_view(
        &mut self,
        id: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Entity<TerminalView>> {
        let look = theme::terminal::look(theme::palette(cx));
        if let Some(made) = self.terminals.views.get_mut(&id) {
            if made.look != look {
                made.look = look.clone();
                made.view.update(cx, |view, cx| view.set_look(look, cx));
            }
            return Some(made.view.clone());
        }
        let shown = if let Some(shown) = self.terminals.sources.get(&id) {
            shown.clone()
        } else {
            let shown = self.chat_source(id, cx)?;
            self.terminals.sources.insert(id, shown.clone());
            shown
        };
        let client = self.terminals.client(&shown.host)?;
        let roots = (self.workspace.terminal_tabs())
            .find(|(_, tab)| *tab == id)
            .and_then(|(unit, _)| unit.local())
            .map(Path::to_path_buf);
        let view = cx.new(|cx| {
            let mut view = TerminalView::new(client, shown.source, look.clone(), window, cx);
            view.set_link_roots(roots.into_iter().collect());
            view
        });
        let events = cx.subscribe_in(&view, window, move |this, _, event, window, cx| {
            this.terminal_event(id, event, window, cx);
        });
        let responsive = cx.new(|cx| responsive::ResponsiveTerminal::new(id, view.clone(), cx));
        let made = Made {
            host: shown.host,
            view: view.clone(),
            responsive,
            look,
            pinned: false,
            seen: Cell::new(true),
            _events: events,
        };
        self.terminals.views.insert(id, made);
        self.terminals.tell_unreached(cx);
        Some(view)
    }

    /// What terminal `id`'s pane shows once its view is made: the view, beside its activity.
    pub(crate) fn terminal_pane(
        &self,
        id: u64,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let view = self.terminals.views.get(&id)?.responsive.clone();
        let view = self.beside_panel(id, view.into_any_element(), p, cx);
        let pane = div()
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .on_action(cx.listener(move |this, _: &beside::ToggleActivity, _, cx| {
                this.toggle_activity(id, cx);
            }))
            .child(div().flex_1().min_h_0().child(view))
            .children(self.terminal_held(id))
            .into_any_element();
        Some(pane)
    }

    /// The shown tab's first terminal pane: its terminal's id and view, if it's made.
    fn shown(&self) -> Option<(u64, Option<Entity<TerminalView>>)> {
        let tab = self.workspace.tab_shown()?;
        let id = tab.panes().iter().find_map(|pane| pane.shell())?;
        Some((id, self.terminals.view(id)))
    }

    /// The view of the terminal tab shown, if it's made.
    #[cfg(feature = "visual-check")]
    pub fn shown_terminal(&self) -> Option<Entity<TerminalView>> {
        self.shown()?.1
    }

    /// Takes away the terminal tab shown, as quitting the app does: the terminal stays in the
    /// daemon.
    #[cfg(feature = "visual-check")]
    pub fn let_go_of_shown_terminal(&mut self, cx: &mut Context<Self>) {
        if let Some((id, _)) = self.shown() {
            self.close_terminal_tab(id, cx);
        }
    }

    /// This machine's terminals: the client the terminals use, and the daemon.
    #[cfg(feature = "visual-check")]
    pub fn own_terminals(&self, cx: &App) -> Option<OwnTerminals> {
        crate::hosts::Hosts::global(cx).own_terminals().cloned()
    }

    /// Looks for every host's running terminals again, as the app does when it starts.
    #[cfg(feature = "visual-check")]
    pub fn restore_terminals_again(&mut self, cx: &mut Context<Self>) {
        for of in self.terminals.by_host.values_mut() {
            of.restored.clear();
        }
        self.restore_terminals(cx);
    }

    fn terminal_event(
        &mut self,
        id: u64,
        event: &TerminalEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let title = match event {
            TerminalEvent::Title(title) if !title.is_empty() => title.clone(),
            TerminalEvent::Opened(record) => {
                let Some(host) = self.terminals.host_of(id) else {
                    return;
                };
                self.terminals.of_mut(host).states.upsert(record);
                let name = record.name.clone();
                let source = Source::Existing {
                    handle: record.handle.clone(),
                    name: name.clone(),
                    name_from: record.name_from,
                };
                self.terminals.sources.insert(id, Shown { host, source });
                self.type_waiting(cx);
                if self.terminals.draws_chat(host, &record.handle) {
                    return;
                }
                name
            }
            TerminalEvent::Closed => {
                self.terminal_closed(id, cx);
                return;
            }
            TerminalEvent::ReplaceDaemon => {
                self.replace_daemon(cx);
                return;
            }
            TerminalEvent::Responsive => {
                if let Some(made) = self.terminals.views.get_mut(&id) {
                    let pinned = made.view.read(cx).pinned().is_some();
                    if made.pinned != pinned {
                        made.pinned = pinned;
                        cx.notify();
                    }
                }
                return;
            }
            TerminalEvent::OpenLink(target) => {
                self.open_link(target, window, cx);
                return;
            }
            TerminalEvent::Title(_)
            | TerminalEvent::Bell
            | TerminalEvent::Exited(_)
            | TerminalEvent::PinRefused(..)
            | TerminalEvent::Behind(_) => return,
        };
        let chats = self.chats().clone();
        let named = |chat: Option<&CliChat>| {
            let marked = chat
                .and_then(|chat| chats.read(cx).provider_status(&chat.provider, cx)?.cli.as_ref())
                .is_some_and(|cli| cli.marks_title);
            let title = if marked { cli_chat::unmarked(&title) } else { &title };
            title.to_owned().into()
        };
        if self.workspace.retitle_terminal(id, named) {
            cx.notify();
        }
    }

    /// Opens what a link ⌘-clicked in a terminal names: a file in a tab, at its line when
    /// the link gives one, or a page in the browser.
    fn open_link(&mut self, target: &LinkTarget, window: &mut Window, cx: &mut Context<Self>) {
        match target {
            LinkTarget::File { path, line, .. } => {
                let at = line.map(crate::files::At::printed_line);
                self.open_path(path, at, window, cx);
            }
            LinkTarget::Url(url) => cx.open_url(url),
        }
    }
}

#[cfg(test)]
pub(crate) mod budget;
#[cfg(test)]
mod keys;
