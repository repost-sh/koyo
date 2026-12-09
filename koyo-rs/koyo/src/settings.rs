//! The user's settings, kept in `settings.json` under the app's folder in Application Support
//! (`KOYO_CONFIG_DIR` points elsewhere). Each module reads its part at startup and writes
//! changes back through `update`, which saves once they settle.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use gpui_kit::{App, Context, Global, Subscription, Task, Window};
use serde::{Deserialize, Serialize};

mod accounts;
mod actions;
mod carry;
mod chat_activity;
mod chat_backdrop;
mod chat_cli;
mod chat_details;
mod chat_mode;
mod chat_provider;
mod chat_verbosity;
mod chat_width;
mod devices;
mod file;
mod fonts;
mod into_focus;
mod language_servers;
mod loose_pages;
mod menus;
mod migration;
mod picks;
mod placement;
mod project_scripts;
mod save_scope;
#[cfg(target_os = "macos")]
mod watch;

pub use accounts::{AccountSettings, SetAccountsThreshold};
pub use chat_activity::{ChatActivity, SetChatActivity};
pub use chat_backdrop::{ChatBackdrop, Quality, Surface};
pub use chat_cli::{
    ChatCli, ClearCliArguments, CliText, Harness, RemoveCliArgument, ResetChatCli, SetChatHarness,
    SetUpCli, add_cli_arguments, cli_effort_label, cli_effort_menu, cli_mode_label,
    cli_mode_menu, line, write_cli_text,
};
pub use chat_details::{ChatDetails, DetailsItem, FlipDetailsItem};
pub use chat_mode::{SetChatMode, chat_mode_label, chat_mode_menu};
pub use chat_provider::{
    SetDefaultChatProvider, antigravity_auth_label, antigravity_auth_menu, provider_path,
    provider_path_mut,
};
pub use chat_verbosity::{Preset, SetChatVerbosity, Shows, Step, Verbosity};
pub use chat_width::{ChatWidth, SetChatWidth};
pub use devices::MOST_SIMULATORS_AT_ONCE;
#[cfg(any(test, feature = "visual-check"))]
pub use fonts::LARGEST_CHAT_SIZE;
pub use fonts::{
    CHAT_SIZES, Fonts, SetChatTextSize, SetCodeFont, SetInterfaceFont, chat_size_menu,
};
pub use language_servers::{LanguageServers, Scope, SetLanguageServer};
pub use loose_pages::{LoosePages, SetLoosePages};
pub use menus::{checked_items, checked_menu};
pub use picks::{SetBranchPrefix, SetMostLanguageServers, SetPreviewFiles};
#[cfg(test)]
pub use placement::SetAddressBar;
pub use placement::{AddressBar, SetTabs, Tabs};
pub(crate) use migration::objects_within;
pub use project_scripts::{ProjectScript, ProjectScripts};
pub use save_scope::{SaveScope, SetSaveScope};

use crate::blocking::{self, Blocking};
use crate::gradient::GradientTheme;
use crate::key_repeat::KeyRepeat;
use crate::place::before::Naming;
use crate::theme::{self, ThemePreference};

const FILE: &str = "settings.json";
/// How long changes must settle before they are written, so a drag saves once.
pub(crate) const SAVE_DELAY: Duration = Duration::from_millis(500);

/// What the branches of new worktrees are named under: `<prefix>/<name>`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum BranchPrefix {
    /// The GitHub username git's config or the GitHub CLI knows; no prefix if neither does.
    #[default]
    GitHubUser,
    Custom(String),
    None,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "a settings file: each switch is one"
)]
pub struct Settings {
    pub appearance: ThemePreference,
    pub light_theme: GradientTheme,
    pub dark_theme: GradientTheme,
    /// What text is in, and how big a chat's is.
    pub fonts: Fonts,
    /// How long a tab shown in another's place, or a page coming back, takes to come into
    /// focus from blurred, in milliseconds (`docs/layout.md`, Coming into focus). Read through
    /// [`Settings::focus_fade`].
    pub focus_fade_ms: u64,
    /// How blurred a tab shown in another's place is at first, in points: how far the renderer
    /// spreads each colour (a standard deviation), which eases to nothing over `focus_fade_ms`
    /// (`theme::into_focus::paint`).
    pub focus_blur_pt: f32,
    /// Where every tab is.
    pub tabs: Tabs,
    /// Where the address of the page shown is, with back, forward and reload.
    pub address_bar: AddressBar,
    pub sidebar_width: f32,
    pub changes_files_width: f32,
    /// The Files panel's width, its tree's.
    pub files_tree_width: f32,
    /// The Environment panel's width.
    pub environment_width: f32,
    /// Whether a file picked in the tree, by a click or the arrow keys, opens in a preview
    /// tab the next one picked takes over, rather than in a tab of its own.
    pub preview_files: bool,
    /// What ⌘S saves: the file shown, or every file with unsaved edits in the window.
    pub save_scope: SaveScope,
    /// How a markdown file opens: as it reads, as GitHub shows it, or as its code. Opened at a
    /// place in its text, a search result say, it opens as code either way.
    pub markdown_opens_as: crate::files::MarkdownMode,
    /// Whether the types and parameter names a language server infers are shown greyed in
    /// the code where they'd go (inlay hints). On, as in Zed and VS Code.
    pub inlay_hints: bool,
    /// Whether a language server's own reading of the code colours it over the grammar's
    /// (semantic tokens): methods, fields, parameters, types in macros, doc comments; and
    /// the names in a language with no grammar here. On, as in VS Code.
    pub semantic_colouring: bool,
    pub sidebar_open_on_launch: bool,
    /// Whether the pointer coming over a pane of a split, or the Changes or Files panel beside
    /// the panes, puts the person in it, with the keyboard, as a click does. On unless turned off.
    pub focus_follows_mouse: bool,
    /// The spaces the sidebar shows the projects in (`docs/sidebar.md` 9), each its projects in
    /// the order the sidebar lists them, and the one it shows, by its place among them. The
    /// projects are their hosts' (`workspace_service`).
    pub spaces: Vec<crate::spaces::Space>,
    pub space: usize,
    /// What projects are called and show as in Koyo, by their main checkout.
    pub project_looks: crate::spaces::ProjectLooks,
    /// Whether the person put the empty zone for pinned tabs away (`docs/sidebar.md` 11): it shows
    /// again only while a page's tab is dragged.
    pub pinned_zone_dismissed: bool,
    /// Whether each space lists loose pages of its own or every space the same ones.
    pub loose_pages: LoosePages,
    pub branch_prefix: BranchPrefix,
    /// The most language servers running at once, or `None` (`null`) for no limit, as in Zed
    /// and VS Code. rust-analyzer takes a few gigabytes on a big workspace; past this, the
    /// least recently used one stops for the next.
    pub most_language_servers: Option<usize>,
    /// Whether a language server stops once it has had no file open for ten minutes. Off,
    /// as in Zed and VS Code: a server runs only once a file of its language is open, and
    /// starting it again means indexing again.
    pub stop_idle_language_servers: bool,
    /// Which language servers run, everywhere and in each project.
    pub language_servers: LanguageServers,
    /// How much of what an agent did along the way shows in a chat.
    pub chat_verbosity: Verbosity,
    /// What the details card over a chat shows, and whether it's up.
    pub chat_details: ChatDetails,
    /// Whether a chat's agent keeps a plan of its task with Koyo's progress tool, which the chat's
    /// details card shows (`docs/chat.md` 5.5).
    pub chat_progress: bool,
    /// How wide a chat's timeline and composer get.
    pub chat_width: ChatWidth,
    /// Whether scrolling back up through a chat's section brings the prompt it answers down at the
    /// chat's top once that prompt's own place has gone by.
    pub floating_prompts: bool,
    /// What the composer's edge does while the agent or a subagent works.
    pub chat_activity: ChatActivity,
    /// The wallpaper behind a chat (`docs/chat-backdrop.md`).
    pub chat_backdrop: ChatBackdrop,
    /// The commands a person keeps for each project.
    pub project_scripts: ProjectScripts,
    /// How hard the agent works in a chat not set to anything else, as far as its model can.
    pub chat_effort: koyo_agent::protocol::model::Effort,
    /// What a new chat may do without asking; with none, what Claude's own settings say.
    pub chat_mode: Option<koyo_agent::protocol::model::Mode>,
    /// Which provider new chats start on (`"claude"`, `"antigravity"`, `"gemini"`, `"opencode"`).
    pub default_chat_provider: String,
    /// Where the `claude` program is; with none, it's looked for.
    pub claude_path: Option<String>,
    /// Where the `agy` program is; with none, it's looked for.
    pub antigravity_path: Option<String>,
    /// Default sign-in method for isolated Antigravity profiles.
    pub antigravity_auth_method: Option<koyo_agent::protocol::methods::AntigravityAuthMethod>,
    /// Where the `gemini` program is; with none, it's looked for.
    pub gemini_path: Option<String>,
    /// Whether the Enterprise / API-key Gemini CLI provider is shown in the model menu.
    pub gemini_enabled: bool,
    /// Where the `opencode` program is; with none, it's looked for.
    pub opencode_path: Option<String>,
    /// How each provider's chats run in its own CLI, by provider; one not named runs its
    /// chats in Koyo's chat view.
    pub chat_clis: std::collections::BTreeMap<String, ChatCli>,
    /// Whether a chat's agent drives Koyo with Koyo's own tools: its MCP server, registered in
    /// each session a chat opens, and trusted as an agent in a Koyo terminal is.
    pub koyo_tools: bool,
    /// Whether Koyo adds its own instructions to a chat's; off, a chat has only its agent's
    /// and the person's.
    pub chat_instructions: bool,
    /// How a held arrow key repeats.
    pub key_repeat: KeyRepeat,
    /// Where a page's `DevTools` open, and the room they take docked.
    pub devtools: crate::browser::DevtoolsPlace,
    /// The search engine words typed as an address go to.
    pub search_engine: crate::browser::SearchEngine,
    /// Whether the new-tab launcher asks the search engine what it suggests for what's typed.
    pub search_suggestions: bool,
    /// Whether a download asks where it goes, in the system's save panel; off, or for an
    /// agent's page, it goes to `downloads_dir`.
    pub downloads_ask: bool,
    /// The folder downloads go to without asking; the Downloads folder when none.
    pub downloads_dir: Option<PathBuf>,
    /// Whether a page that goes full screen, as a video does, takes the whole screen; off, it
    /// fills its pane (`browser/fullscreen.rs`).
    pub fullscreen_fills_screen: bool,
    /// What quitting does with the terminals still running.
    pub on_quit: crate::quitting::OnQuit,
    /// Whether agents have a desktop of their own to drive apps on (`docs/agent-desktop.md`):
    /// on, Koyo keeps one more desktop in Mission Control while it runs. Only the person
    /// changes it, in Settings.
    pub agent_desktop: bool,
    /// How many of Koyo's simulators may run at once (`docs/devices.md` 10): an agent's
    /// `device_open` past it is refused, the person's own Start asks first. Only the person
    /// changes it, in Settings → Devices. Read through [`Settings::simulators_at_once`].
    pub simulators_at_once: u8,
    /// Whether clients outside Koyo's terminals may control the app, on which port the
    /// MCP server listens for them, and the clients the person allowed. Only the person
    /// changes it, in Settings: no app-control operation reads or sets it.
    #[serde(rename = "externalControl")]
    pub external_control: crate::control::Policy,
    /// Claude accounts: whether Koyo manages the login, and auto-switch (`docs/claude-accounts.md`).
    pub accounts: AccountSettings,
    /// The destination a host was last added over SSH by, as it was typed, which Settings →
    /// Remote access offers again for the same command (`docs/remote.md` 8.1). Only the person
    /// sets it, by adding a host.
    pub ssh_destination: Option<String>,
}

impl Settings {
    /// The gradient theme for the dark or the light appearance.
    pub fn theme(&self, dark: bool) -> &GradientTheme {
        if dark {
            &self.dark_theme
        } else {
            &self.light_theme
        }
    }

    pub fn theme_mut(&mut self, dark: bool) -> &mut GradientTheme {
        if dark {
            &mut self.dark_theme
        } else {
            &mut self.light_theme
        }
    }

    /// The sidebar's width, kept within its limits even if the file says otherwise.
    pub fn sidebar_width(&self) -> f32 {
        self.sidebar_width
            .clamp(theme::SIDEBAR_MIN_WIDTH, theme::SIDEBAR_MAX_WIDTH)
    }
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            appearance: ThemePreference::default(),
            light_theme: GradientTheme::default(),
            dark_theme: GradientTheme::default(),
            fonts: Fonts::default(),
            focus_fade_ms: 300,
            focus_blur_pt: 8.,
            tabs: Tabs::default(),
            address_bar: AddressBar::default(),
            sidebar_width: theme::SIDEBAR_WIDTH,
            changes_files_width: theme::CHANGES_FILES_WIDTH,
            files_tree_width: theme::FILES_TREE_WIDTH,
            environment_width: theme::ENVIRONMENT_WIDTH,
            preview_files: true,
            save_scope: SaveScope::default(),
            markdown_opens_as: crate::files::MarkdownMode::Preview,
            inlay_hints: true,
            semantic_colouring: true,
            sidebar_open_on_launch: true,
            focus_follows_mouse: true,
            spaces: Vec::new(),
            space: 0,
            project_looks: crate::spaces::ProjectLooks::new(),
            pinned_zone_dismissed: false,
            loose_pages: LoosePages::default(),
            branch_prefix: BranchPrefix::default(),
            most_language_servers: None,
            stop_idle_language_servers: false,
            language_servers: language_servers::every_server(),
            chat_verbosity: Verbosity::default(),
            chat_details: ChatDetails::default(),
            chat_progress: true,
            chat_width: ChatWidth::default(),
            floating_prompts: true,
            chat_activity: ChatActivity::default(),
            chat_backdrop: ChatBackdrop::default(),
            project_scripts: ProjectScripts::default(),
            chat_effort: koyo_agent::protocol::model::Effort::Xhigh,
            chat_mode: None,
            default_chat_provider: crate::providers::CLAUDE.to_owned(),
            claude_path: None,
            antigravity_path: None,
            antigravity_auth_method: None,
            gemini_path: None,
            opencode_path: None,
            gemini_enabled: false,
            chat_clis: std::collections::BTreeMap::new(),
            koyo_tools: true,
            chat_instructions: true,
            key_repeat: KeyRepeat::default(),
            devtools: crate::browser::DevtoolsPlace::default(),
            search_engine: crate::browser::SearchEngine::Google,
            search_suggestions: true,
            downloads_ask: false,
            downloads_dir: None,
            fullscreen_fills_screen: true,
            on_quit: crate::quitting::OnQuit::default(),
            agent_desktop: false,
            simulators_at_once: 2,
            external_control: crate::control::Policy::default(),
            accounts: AccountSettings::default(),
            ssh_destination: None,
        }
    }
}

/// The folder the app keeps what it fetches in, language servers among it: the one its
/// daemons and relays find, wherever `KOYO_DATA_DIR` points or the app's own.
pub fn data_dir() -> Option<PathBuf> {
    koyo_daemon::data_dir()
}

/// The settings, and their file's bookkeeping apart from them in a cell: noting a save or a
/// read of the file tells none of the settings' observers anything changed.
struct Store {
    settings: Settings,
    path: Option<PathBuf>,
    file: RefCell<OnDisk>,
}

#[derive(Default)]
struct OnDisk {
    /// The save waiting for changes to settle; replacing it cancels it.
    pending: Option<Task<()>>,
    /// Whether a change made in the app is still to be written, so the file doesn't undo it.
    unsaved: bool,
    /// When the file was last changed as the app knows it, read or written.
    seen: Option<SystemTime>,
}

impl Global for Store {}

/// Where the settings file is: in `KOYO_CONFIG_DIR` when it's set, else in the app's folder; a
/// test keeps none.
pub fn file_path() -> Option<PathBuf> {
    std::env::var_os("KOYO_CONFIG_DIR")
        .map(PathBuf::from)
        .or_else(|| dirs::data_dir().map(|dir| koyo_daemon::app_folder(&dir)))
        .map(|dir| dir.join(FILE))
        .filter(|_| !cfg!(test))
}

/// Loads the settings, carried over with what `naming` names if they're kept as the builds before
/// kept them, falling back to the defaults for a missing or unreadable file, and watches the file
/// for an edit made outside the app.
pub fn init(cx: &mut App, naming: &Naming<'_>, may: Blocking<'_>) {
    let path = file_path();
    let mut settings: Settings = (path.as_deref())
        .map(|path| file::load(path, naming, may))
        .unwrap_or_default();
    settings.put_spaces_right();
    let seen = path.as_deref().and_then(|path| file::modified(path, may));
    let file = RefCell::new(OnDisk {
        seen,
        ..OnDisk::default()
    });
    #[cfg(target_os = "macos")]
    if let Some(path) = &path {
        watch::start(path.clone(), seen, cx);
    }
    cx.set_global(Store {
        settings,
        path,
        file,
    });
    actions::init(cx);
    crate::kept_file::write_on_quit(cx, file::due_at_quit);
}

pub fn get(cx: &App) -> &Settings {
    &cx.global::<Store>().settings
}

/// Where the settings are saved, if the app has a folder to save them in.
pub fn path(cx: &App) -> Option<&Path> {
    cx.global::<Store>().path.as_deref()
}

/// Re-renders the observing view whenever a setting changes.
pub fn observe<V: 'static>(cx: &mut Context<V>) -> Subscription {
    cx.observe_global::<Store>(|_, cx| cx.notify())
}

/// Calls `changed` whenever a setting changes.
pub fn on_change<V: 'static>(
    cx: &mut Context<V>,
    changed: impl FnMut(&mut V, &mut Context<V>) + 'static,
) -> Subscription {
    cx.observe_global::<Store>(changed)
}

/// Calls `changed` whenever a setting changes, for as long as the subscription is kept.
pub fn observe_app(cx: &mut App, changed: impl FnMut(&mut App) + 'static) -> Subscription {
    cx.observe_global::<Store>(changed)
}

/// Calls `changed` whenever a setting changes, with the window `cx`'s view is in.
pub fn observe_in<V: 'static>(
    window: &Window,
    cx: &mut Context<V>,
    changed: impl FnMut(&mut V, &mut Window, &mut Context<V>) + 'static,
) -> Subscription {
    cx.observe_global_in::<Store>(window, changed)
}

/// Applies `change` and saves once changes settle, if it changed anything. Observers only
/// hear about changes, so a change to nothing does not re-render them.
pub fn update(cx: &mut App, change: impl FnOnce(&mut Settings)) {
    let mut settings = get(cx).clone();
    change(&mut settings);
    if settings == *get(cx) {
        return;
    }
    cx.global_mut::<Store>().settings = settings;
    let save = cx.spawn(async move |cx| {
        cx.background_executor().timer(SAVE_DELAY).await;
        if let Some((path, json)) = cx.update(file::encode) {
            let landed = cx.update(|cx| crate::kept_file::write(path.clone(), json, cx));
            let _ = landed.await;
            let seen = blocking::spawn(cx.background_executor(), move |may| {
                file::modified(&path, may)
            })
            .await;
            cx.update(|cx| {
                let mut file = cx.global::<Store>().file.borrow_mut();
                (file.unsaved, file.seen) = (false, seen);
            });
        }
    });
    let mut file = cx.global::<Store>().file.borrow_mut();
    (file.pending, file.unsaved) = (Some(save), true);
}

#[cfg(test)]
pub(crate) mod tests;
