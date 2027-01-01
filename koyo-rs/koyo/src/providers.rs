//! The harnesses as the app shows them (`koyo_agent::harness::Harness`): each one's brand
//! icon and whether its chats run in Koyo's chat view ([`Shown`]), ordering, and visibility.
//! Kept in a cycle-free leaf module so model, settings, menu, shell, and chat can all share it.

use std::sync::{Arc, LazyLock};

use gpui_kit::{Image, ImageFormat, Img, Styled as _, img, px};
use koyo_agent::harness::Harness;
use koyo_agent::methods::{ProviderState, ProviderStatus};

pub const CLAUDE: &str = Harness::Claude.word();
pub const ANTIGRAVITY: &str = Harness::Antigravity.word();
pub const GEMINI: &str = Harness::Gemini.word();
pub const GROK: &str = Harness::Grok.word();

/// Corner radius for provider/page favicons across tabs, chips, and menus.
pub const ICON_CORNERS: f32 = 2.;

/// What the app shows of a harness, and how it runs its chats.
pub trait Shown {
    /// Its brand icon.
    fn favicon(self) -> Arc<Image>;

    /// Whether its chats can run in Koyo's chat view; one that can't runs them in its own CLI
    /// only. What new chats go by before the host says (`ProviderStatus::chat_view`), as a
    /// window coming back opens its new chats before.
    fn has_chat_view(self) -> bool;
}

impl Shown for Harness {
    fn favicon(self) -> Arc<Image> {
        match self {
            Harness::Claude => Arc::clone(&CLAUDE_ICON),
            Harness::Antigravity | Harness::Gemini => Arc::clone(&GEMINI_ICON),
            Harness::Grok => Arc::clone(&GROK_ICON),
            Harness::Opencode => Arc::clone(&OPENCODE_ICON),
        }
    }

    fn has_chat_view(self) -> bool {
        match self {
            Harness::Claude | Harness::Antigravity | Harness::Gemini | Harness::Grok => true,
            Harness::Opencode => false,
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

static OPENCODE_ICON: LazyLock<Arc<Image>> = LazyLock::new(|| {
    let svg = include_bytes!("chat/opencode.svg").to_vec();
    Arc::new(Image::from_bytes(ImageFormat::Svg, svg))
});

static GROK_ICON: LazyLock<Arc<Image>> = LazyLock::new(|| {
    let svg = include_bytes!("chat/grok.svg").to_vec();
    Arc::new(Image::from_bytes(ImageFormat::Svg, svg))
});

/// The harness the host knows as `provider`, Claude for one that isn't Koyo's own, as a test's.
fn shown(provider: &str) -> Harness {
    provider.parse().unwrap_or(Harness::Claude)
}

/// Brand SVG favicon for `provider`, falling back to Claude for unknown or test providers.
pub fn favicon(provider: &str) -> Arc<Image> {
    shown(provider).favicon()
}

/// Brand icon image sized to `size` px with standard favicon corner rounding.
pub fn icon(provider: &str, size: f32) -> Img {
    img(favicon(provider))
        .size(px(size))
        .rounded(px(ICON_CORNERS))
        .flex_shrink_0()
}

/// Full display name of `provider` in settings and setup banners, Claude's for one that isn't
/// Koyo's own.
pub fn display_name(provider: &str) -> &'static str {
    shown(provider).name()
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

/// Sort rank for `provider`: built-ins follow [`Harness::ALL`], unknown/test providers keep host
/// order.
pub fn display_rank(provider: &str) -> usize {
    (Harness::ALL.iter())
        .position(|harness| harness.word() == provider)
        .unwrap_or(usize::MAX)
}
