//! Built-in chat provider identities, brand icons, display names, ordering, and visibility.
//! Kept in a cycle-free leaf module so model, settings, menu, shell, and chat can all share it.

use std::sync::{Arc, LazyLock};

use gpui_kit::{App, Global, Image, ImageFormat, Img, Styled as _, img, px};
#[cfg(any(test, feature = "visual-check"))]
use koyo_agent::protocol::cli::CliStatus;
#[cfg(any(test, feature = "visual-check"))]
use koyo_agent::protocol::methods::ProviderCapabilities;
use koyo_agent::protocol::methods::{ProviderState, ProviderStatus};

pub const CLAUDE: &str = "claude";
pub const ANTIGRAVITY: &str = "antigravity";
pub const GEMINI: &str = "gemini";

/// Corner radius for provider/page favicons across tabs, chips, and menus.
pub const ICON_CORNERS: f32 = 2.;

/// Display order for built-in provider groups in the model menu and settings.
pub const ORDER: [&str; 3] = [CLAUDE, ANTIGRAVITY, GEMINI];

/// Typed identity for Koyo's built-in chat providers (used in settings actions and path lookup).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KnownProvider {
    Claude,
    Antigravity,
    Gemini,
}

impl KnownProvider {
    /// All of them, in the order menus and settings show them.
    pub const ALL: [KnownProvider; 3] = [
        KnownProvider::Claude,
        KnownProvider::Antigravity,
        KnownProvider::Gemini,
    ];

    /// What the agent host knows it by.
    pub const fn id(self) -> &'static str {
        match self {
            KnownProvider::Claude => CLAUDE,
            KnownProvider::Antigravity => ANTIGRAVITY,
            KnownProvider::Gemini => GEMINI,
        }
    }

    pub const fn display_name(self) -> &'static str {
        match self {
            KnownProvider::Claude => "Claude Code",
            KnownProvider::Antigravity => "Google Antigravity",
            KnownProvider::Gemini => "Gemini CLI",
        }
    }
}

static CLAUDE_ICON: LazyLock<Arc<Image>> = LazyLock::new(|| {
    let svg = include_bytes!("chat/claude.svg").to_vec();
    Arc::new(Image::from_bytes(ImageFormat::Svg, svg))
});

static GEMINI_ICON: LazyLock<Arc<Image>> = LazyLock::new(|| {
    let svg = include_bytes!("chat/gemini.svg").to_vec();
    Arc::new(Image::from_bytes(ImageFormat::Svg, svg))
});

/// Brand SVG favicon for `provider`, falling back to Claude for unknown or test providers.
pub fn favicon(provider: &str) -> Arc<Image> {
    match provider {
        ANTIGRAVITY | GEMINI => Arc::clone(&GEMINI_ICON),
        _ => Arc::clone(&CLAUDE_ICON),
    }
}

/// Brand icon image sized to `size` px with standard favicon corner rounding.
pub fn icon(provider: &str, size: f32) -> Img {
    img(favicon(provider))
        .size(px(size))
        .rounded(px(ICON_CORNERS))
        .flex_shrink_0()
}

/// Full display name of `provider` in settings and setup banners.
pub fn display_name(provider: &str) -> &'static str {
    match provider {
        ANTIGRAVITY => KnownProvider::Antigravity.display_name(),
        GEMINI => KnownProvider::Gemini.display_name(),
        _ => KnownProvider::Claude.display_name(),
    }
}

/// Whether the provider the host says `status` of is one a new chat can be on: ready, and one
/// the person has on.
pub fn offered(status: &ProviderStatus, gemini_enabled: bool) -> bool {
    status.state == ProviderState::Ready && is_enabled(&status.provider, gemini_enabled)
}

/// Whether `provider` should appear in menus given `gemini_enabled`.
pub fn is_enabled(provider: &str, gemini_enabled: bool) -> bool {
    provider != GEMINI || gemini_enabled
}

/// What the agent host last said of every provider (`providers.status`), kept here for the
/// settings pages: a page is built from the app alone and reaches no chat.
struct Statuses(Vec<ProviderStatus>);

impl Global for Statuses {}

/// Keeps what the host said of the providers.
pub fn statuses_heard(statuses: Vec<ProviderStatus>, cx: &mut App) {
    cx.set_global(Statuses(statuses));
}

/// What the host last said of `provider`, under Koyo's settings as it last had them: none
/// before it said anything.
pub fn status(provider: KnownProvider, cx: &App) -> Option<&ProviderStatus> {
    status_of(provider.id(), cx)
}

/// What the host last said of the provider it knows as `id`.
pub fn status_of<'a>(id: &str, cx: &'a App) -> Option<&'a ProviderStatus> {
    let statuses = &cx.try_global::<Statuses>()?.0;
    statuses.iter().find(|status| status.provider == id)
}

/// What the host says of `provider` when it's installed and ready, with its own CLI if its
/// chats can run in one.
#[cfg(any(test, feature = "visual-check"))]
pub fn said(provider: KnownProvider, cli: Option<CliStatus>) -> ProviderStatus {
    ProviderStatus {
        provider: provider.id().to_owned(),
        name: provider.display_name().to_owned(),
        state: ProviderState::Ready,
        executable: Some(format!("/usr/local/bin/{}", provider.id())),
        version: None,
        account: None,
        message: None,
        capabilities: ProviderCapabilities::all(),
        auth_method: None,
        install_command: None,
        sign_in_command: None,
        instructions: None,
        cli,
    }
}

/// How the host says a CLI at `program` runs chats, with nothing of Koyo's added and no setup.
#[cfg(any(test, feature = "visual-check"))]
pub fn cli_said(program: &str) -> CliStatus {
    CliStatus {
        program: program.to_owned(),
        adds: Vec::new(),
        arguments: Vec::new(),
        setup: None,
        instructions: None,
        marks_title: false,
    }
}

/// Sort rank for `provider`: built-ins follow [`ORDER`], unknown/test providers keep host order.
pub fn display_rank(provider: &str) -> usize {
    ORDER
        .iter()
        .position(|known| *known == provider)
        .unwrap_or(usize::MAX)
}
