//! The terminals the tabs show, and only tabs (`docs/terminals.md` 7.1): the app's client of
//! each host's daemon, as the hosts registry gives it (`crate::hosts`), this machine's being the
//! one this install runs as `koyo termd`, and a view per terminal, made the first time its tab is
//! drawn so a tab never looked at never attaches. A terminal is known by its host and its handle,
//! which its daemon gives it as it opens: the same handle on two hosts is two terminals
//! (`docs/remote.md` 6.1), and a tab comes only once its terminal is open (`open.rs`). Closing a
//! tab ends its terminal; quitting the app can leave terminals running, and they come back as
//! tabs when it opens again.

use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::path::Path;

use gpui_kit::{App, Entity, ParentElement as _, Styled as _, Subscription, div};
use koyo_host::daemons::Daemon;
use koyo_term::{Look, OwnTerminals, TerminalView};
use koyo_term_control::{OwnDaemon, TermDir};

use crate::model::{TermRef, Win};
use crate::place::{HostId, Seat, WorktreeId};
use crate::settings;
use crate::shell::Shared;
use crate::theme::Palette;

mod beside;
mod chat;
mod follow;
mod gone;
mod group;
mod header;
mod moved;
mod open;
mod panel;
mod renew;
mod replace;
mod responsive;
mod restore;
mod sight;
pub(crate) mod states;
mod stop;
mod views;
#[cfg(feature = "visual-check")]
pub mod visual;
mod watch;

pub use group::{with_alone_menu, with_tab_menu};
pub(crate) use open::Goes;
pub(crate) use stop::close_all;

#[derive(Default)]
pub struct Terminals {
    /// The terminals of tabs that ended with the daemon they ran under, which their views run
    /// again by their handles once made (`restore.rs`).
    respawning: HashSet<TermRef>,
    /// The terminals that ended for good whose panes show a new shell in their place once they're
    /// shown: a tab's the person closed, brought back by ⌘⇧T, and a tab's whose checkout moved to
    /// another host (`renew.rs`).
    renewing: HashSet<TermRef>,
    /// What's being opened for the panes that wait for it, or couldn't be (`renew.rs`, `chat.rs`).
    opening: HashMap<open::Awaited, open::Opening>,
    views: HashMap<TermRef, Made>,
    /// The terminals a list given on their host's open connection has yet to say still run:
    /// those the window brought back, and a host's whose connection ended (`restore.rs`).
    unconfirmed: HashSet<TermRef>,
    /// Each host's terminals as its daemon says them, and how the window follows them
    /// (`follow.rs`).
    by_host: HashMap<HostId, follow::OfHost>,
    /// The activity panels shown, by terminal, and their share of the pane once dragged.
    panels: HashMap<TermRef, Entity<panel::ActivityPanel>>,
    panel_share: Option<f32>,
    /// How wide the terminal groups' lists are, once the person dragged one.
    list_width: Option<f32>,
    /// What a chat was asked as it was opened, by the chat, until the host that starts its CLI
    /// has heard it (`chat.rs`).
    asked: HashMap<String, chat::FirstMessage>,
    /// The terminals the chats' panes drew when last looked at: each that draws a chat's CLI ends
    /// once none does (`chat.rs`).
    chats: HashSet<TermRef>,
    /// Where each terminal's checkout was when last looked at: one that moved to another host
    /// gets a new shell there (`moved.rs`).
    seats: HashMap<TermRef, (WorktreeId, Seat)>,
    /// The terminals that ended as their checkout moved.
    ended_moving: HashSet<TermRef>,
    /// The terminals of the closes kept to bring back, as last looked at: each ends once its
    /// close is let go (`gone.rs`).
    kept: HashSet<TermRef>,
}

/// A terminal's view once it's made, and responsive mode round it, made with it.
struct Made {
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
    /// What the app hears of the view, and what the window holding its tab does
    /// (`views.rs`).
    _hearing: [Subscription; 2],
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

/// What the window does with the terminals' own actions: a responsive terminal's size picked, a
/// terminal moved between its group and a tab of its own, one of a group ended.
pub fn handle_actions(
    root: gpui_kit::Div,
    cx: &mut gpui_kit::Context<crate::shell::Shell>,
) -> gpui_kit::Div {
    let root = responsive::handle_actions(root, cx);
    group::handle_actions(root, cx)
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

impl Shared {
    /// The shown tab's first terminal pane: its terminal, and its view if it's made.
    fn shown(&self, by: Win) -> Option<(TermRef, Option<Entity<TerminalView>>)> {
        let tab = self.workspace.tab_shown(by)?;
        let terminal = tab
            .panes()
            .iter()
            .find_map(|pane| pane.drawn_shell())?
            .clone();
        let view = self.terminals.view(&terminal);
        Some((terminal, view))
    }

    /// The view of the terminal tab shown, if it's made.
    #[cfg(feature = "visual-check")]
    pub fn shown_terminal(&self, by: Win) -> Option<Entity<TerminalView>> {
        self.shown(by)?.1
    }

    /// Takes away the terminal tab shown, as quitting the app does: the terminal stays in the
    /// daemon.
    #[cfg(feature = "visual-check")]
    pub fn let_go_of_shown_terminal(&mut self, by: Win, cx: &mut gpui_kit::Context<Self>) {
        if let Some((terminal, _)) = self.shown(by) {
            self.close_terminal_tab(&terminal, cx);
        }
    }

    /// This machine's terminals: the client the terminals use, and the daemon.
    #[cfg(feature = "visual-check")]
    pub fn own_terminals(&self, cx: &App) -> Option<OwnTerminals> {
        crate::hosts::Hosts::global(cx).own_terminals().cloned()
    }

    /// Looks for every host's running terminals again, as the app does when it starts.
    #[cfg(feature = "visual-check")]
    pub fn restore_terminals_again(&mut self, cx: &mut gpui_kit::Context<Self>) {
        for of in self.terminals.by_host.values_mut() {
            of.restored.clear();
        }
        self.restore_terminals(cx);
    }
}

#[cfg(test)]
pub(crate) mod budget;
#[cfg(test)]
mod keys;
