//! The terminals the tabs show, and only tabs (`docs/terminals.md` 7.1): the app's one
//! client of the daemon, which runs inside this executable as `koyo termd`, and a view
//! per terminal tab, made the first time the tab is drawn so a tab never looked at never
//! attaches. Closing a tab ends its terminal; quitting the app can leave terminals running,
//! and they come back as tabs when it opens again.

use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use gpui_kit::component::ActiveTheme as _;
use gpui_kit::{
    App, Entity, Hsla, ParentElement as _, Rgba, Styled as _, Subscription, Task, div, px,
};
use koyo_term::{Look, Source, TermClient, TerminalView};
use koyo_term_control::{DaemonCommand, Handle, IfExists, OpenRequest, Selector, TermDir, Theme};

use crate::model::Win;
use crate::settings;
use crate::shell::Shared;
use crate::theme::{self, Palette};

mod beside;
mod chat;
mod gone;
mod header;
mod open;
mod panel;
mod responsive;
mod restore;
mod sight;
pub(crate) mod states;
mod stop;
mod typing;
mod views;
#[cfg(feature = "visual-check")]
pub mod visual;
mod watch;

pub use responsive::handle_actions;
pub(crate) use stop::close_all;

#[derive(Default)]
pub struct Terminals {
    client: Option<Arc<TermClient>>,
    next: u64,
    /// What each terminal tab shows, until its view is made.
    sources: HashMap<u64, Source>,
    views: HashMap<u64, Made>,
    /// Checkouts whose running terminals were looked for, so they're restored once.
    restored: HashSet<PathBuf>,
    /// The tabs the window brought back that the daemon hasn't yet said still run
    /// (`restore.rs`).
    unconfirmed: HashSet<u64>,
    /// What the daemon says of every terminal, and the task that keeps it current.
    states: states::States,
    watching: Option<Task<()>>,
    /// The activity panels shown, by terminal tab, and their share of the pane once dragged.
    panels: HashMap<u64, Entity<panel::ActivityPanel>>,
    panel_share: Option<f32>,
    /// The theme's send to the daemon, waiting for the theme to settle.
    theme_send: Option<Task<()>>,
    /// What to type into a terminal once the daemon says it's at its prompt, by its tab.
    typing: HashMap<u64, String>,
    /// The chats' terminals being closed in the daemon, until it says each is gone
    /// (`chat.rs`).
    ending: HashSet<Handle>,
    /// What a chat was asked as it was opened, by its terminal, until the host that starts
    /// its CLI has heard it (`chat.rs`).
    asked: HashMap<u64, chat::FirstMessage>,
}

/// How long the theme stays the same before the daemon is told it.
const THEME_DELAY: Duration = Duration::from_millis(150);

/// A terminal tab's view once it's made, and responsive mode round it, made with it.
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

/// A client of the terminal daemon: the daemon is this executable run as `koyo termd`,
/// started when none runs and a request needs it. Tests start no daemon and read none, as
/// the user's terminals aren't theirs.
pub(crate) fn daemon_client() -> Option<Arc<TermClient>> {
    let dir = term_dir().filter(|_| !cfg!(test))?;
    Some(TermClient::new(dir, daemon_command()))
}

/// The terminal daemon's folder in the app's data folder.
pub(crate) fn term_dir() -> Option<TermDir> {
    settings::data_dir().map(|data| TermDir::at(data.join("term")))
}

/// The terminal daemon as this executable runs it: `koyo termd`.
pub(crate) fn daemon_command() -> DaemonCommand {
    DaemonCommand {
        program: std::env::current_exe().unwrap_or_else(|error| {
            log::error!("can't find this executable to run the terminal daemon: {error}");
            "koyo".into()
        }),
        args: vec!["termd".into()],
    }
}

/// Binds the terminals' keys; call once when the app starts.
pub fn init(cx: &mut App) {
    beside::init(cx);
}

impl Terminals {
    /// The daemon tells of `record`, as it does of a terminal that opened.
    #[cfg(test)]
    pub(crate) fn heard_of(&mut self, record: &koyo_term_control::TerminalRecord) {
        self.states.upsert(record);
    }

    /// The daemon's client, made on first use: the daemon is this executable run as
    /// `koyo termd`, started when none runs.
    pub(crate) fn client(&mut self) -> Option<Arc<TermClient>> {
        if self.client.is_none() {
            self.client = daemon_client();
        }
        self.client.clone()
    }

    /// Has the daemon tell every terminal's program the app's theme when it changed: once it
    /// settles, as dragging in the theme picker changes it at every frame.
    pub fn tell_theme(&mut self, cx: &App) {
        let Some(client) = self.client() else {
            return;
        };
        let look = look(theme::palette(cx));
        let theme = Theme {
            foreground: look.foreground.into(),
            background: look.background.into(),
            dark: cx.theme().mode.is_dark(),
        };
        if client.keep_theme(theme) {
            let settled = cx.background_executor().timer(THEME_DELAY);
            self.theme_send = Some(cx.background_executor().spawn(async move {
                settled.await;
                client.send_theme(theme);
            }));
        }
    }

    /// The terminal tab `id` shows, once it's known.
    fn handle_of(&self, id: u64) -> Option<&Handle> {
        self.kept(id).map(|(handle, _)| handle)
    }

    /// The tab that shows terminal `handle`, if one does.
    fn tab_of(&self, handle: &Handle) -> Option<u64> {
        (self.sources.iter()).find_map(|(id, source)| match source {
            Source::Existing { handle: shown, .. } if shown == handle => Some(*id),
            _ => None,
        })
    }

    fn add(&mut self, source: Source) -> u64 {
        self.next += 1;
        self.sources.insert(self.next, source);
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

/// How terminals look in the theme `p`.
pub fn look(p: Palette) -> Look {
    Look {
        font: gpui_kit::font(p.mono),
        font_size: px(13.),
        line_height: 1.2,
        padding: px(8.),
        foreground: rgb(p.text),
        background: rgb(p.card),
        cursor: p.text,
        selection: p.accent.opacity(0.3),
    }
}

fn rgb(colour: Hsla) -> koyo_term_engine::Rgb {
    let Rgba { r, g, b, .. } = colour.into();
    let byte = |v: f32| (v.clamp(0., 1.) * 255.).round() as u8;
    koyo_term_engine::Rgb {
        r: byte(r),
        g: byte(g),
        b: byte(b),
    }
}

/// A shell's name in `worktree`, the next free one among `taken`: `zsh`, `zsh-2`, ...
fn free_name(base: &str, taken: &BTreeSet<String>) -> String {
    if !taken.contains(base) {
        return base.to_owned();
    }
    (2..=taken.len() + 1)
        .map(|n| format!("{base}-{n}"))
        .find(|name| !taken.contains(name))
        .unwrap_or_else(|| base.to_owned())
}

fn shell_name() -> String {
    std::env::var("SHELL")
        .ok()
        .and_then(|shell| {
            Path::new(&shell)
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
        })
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| "zsh".into())
}

fn open_request(worktree: &Path, name: String) -> OpenRequest {
    OpenRequest {
        worktree: Some(Selector::Path(worktree.to_path_buf())),
        name,
        command: Vec::new(),
        cwd: None,
        env: BTreeMap::new(),
        size: None,
        labels: BTreeSet::new(),
        if_exists: IfExists::Attach,
        respawn: true,
        chat: None,
    }
}

impl Shared {
    /// The shown tab's first terminal pane: its terminal's id and view, if it's made.
    fn shown(&self, by: Win) -> Option<(u64, Option<Entity<TerminalView>>)> {
        let tab = self.workspace.tab_shown(by)?;
        let id = tab.panes().iter().find_map(|pane| pane.shell())?;
        Some((id, self.terminals.view(id)))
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
        if let Some((id, _)) = self.shown(by) {
            self.close_terminal_tab(id, cx);
        }
    }

    /// The daemon's client the terminals use.
    #[cfg(feature = "visual-check")]
    pub fn terminal_client(&mut self) -> Option<Arc<TermClient>> {
        self.terminals.client()
    }

    /// Looks for the running terminals again, as the app does when it starts.
    #[cfg(feature = "visual-check")]
    pub fn restore_terminals_again(&mut self, cx: &mut gpui_kit::Context<Self>) {
        self.terminals.restored.clear();
        self.restore_terminals(cx);
    }
}

#[cfg(test)]
pub(crate) mod budget;
#[cfg(test)]
mod keys;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_count_up_past_the_taken_ones() {
        let taken = |names: &[&str]| {
            names
                .iter()
                .map(|name| (*name).to_owned())
                .collect::<BTreeSet<_>>()
        };
        assert_eq!(free_name("zsh", &taken(&[])), "zsh");
        assert_eq!(free_name("zsh", &taken(&["zsh"])), "zsh-2");
        assert_eq!(
            free_name("zsh", &taken(&["zsh", "zsh-2", "zsh-3"])),
            "zsh-4"
        );
        assert_eq!(free_name("zsh", &taken(&["zsh-2"])), "zsh");
    }
}
