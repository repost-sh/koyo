//! The harnesses as the app shows them (`koyo_agent::harness::Harness`): each one's brand
//! icon and whether its chats run in Koyo's chat view ([`Shown`]), ordering, and visibility.
//! Kept in a cycle-free leaf module so model, settings, menu, shell, and chat can all share it.

use std::sync::{Arc, LazyLock};

use gpui_kit::component::ActiveTheme as _;
use gpui_kit::{App, Image, ImageFormat, Img, Styled as _, img, px};
use koyo_agent::harness::Harness;
use koyo_agent::methods::{ProviderState, ProviderStatus};

pub const CLAUDE: &str = Harness::Claude.word();
pub const ANTIGRAVITY: &str = Harness::Antigravity.word();
pub const GEMINI: &str = Harness::Gemini.word();
pub const GROK: &str = Harness::Grok.word();

/// Corner radius for provider/page favicons across tabs, chips, and menus.
pub const ICON_CORNERS: f32 = 2.;

/// SpaceXSI's official mark, viewBox width over height (`chat/grok.svg`).
const SPACEXSI_ASPECT: f32 = 624.587 / 248.;

/// What the app shows of a harness, and how it runs its chats.
pub trait Shown {
    /// Its brand icon.
    fn favicon(self, dark: bool) -> Arc<Image>;

    /// Whether its chats can run in Koyo's chat view; one that can't runs them in its own CLI
    /// only. What new chats go by before the host says (`ProviderStatus::chat_view`), as a
    /// window coming back opens its new chats before.
    fn has_chat_view(self) -> bool;
}

impl Shown for Harness {
    fn favicon(self, dark: bool) -> Arc<Image> {
        match self {
            Harness::Claude => Arc::clone(&CLAUDE_ICON),
            Harness::Antigravity | Harness::Gemini => Arc::clone(&GEMINI_ICON),
            Harness::Grok if dark => Arc::clone(&GROK_ICON_DARK),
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

static GROK_ICON_DARK: LazyLock<Arc<Image>> = LazyLock::new(|| {
    let svg = include_bytes!("chat/grok-dark.svg").to_vec();
    Arc::new(Image::from_bytes(ImageFormat::Svg, svg))
});

/// The harness the host knows as `provider`, Claude for one that isn't Koyo's own, as a test's.
fn shown(provider: &str) -> Harness {
    provider.parse().unwrap_or(Harness::Claude)
}

/// Whether the appearance on screen is dark, so a monochrome mark can switch fill.
pub fn dark(cx: &App) -> bool {
    cx.theme().mode.is_dark()
}

/// Brand SVG favicon for `provider`, falling back to Claude for unknown or test providers.
pub fn favicon(provider: &str, dark: bool) -> Arc<Image> {
    shown(provider).favicon(dark)
}

/// How wide `provider`'s mark is when it is `size` tall. SpaceXSI's is the wide official mark.
pub fn icon_width(provider: &str, size: f32) -> f32 {
    favicon_width(&favicon(provider, false), size)
}

/// How wide `image` is when it is `size` tall. SpaceXSI's favicon is the wide official mark.
pub fn favicon_width(image: &Arc<Image>, size: f32) -> f32 {
    if Arc::ptr_eq(image, &GROK_ICON) || Arc::ptr_eq(image, &GROK_ICON_DARK) {
        size * SPACEXSI_ASPECT
    } else {
        size
    }
}

/// Brand icon image sized to `size` px tall with standard favicon corner rounding.
pub fn icon(provider: &str, size: f32, cx: &App) -> Img {
    icon_on(provider, size, dark(cx))
}

/// The same icon as [`icon`], in the fill `dark` asks for.
pub fn icon_on(provider: &str, size: f32, dark: bool) -> Img {
    let image = favicon(provider, dark);
    let width = favicon_width(&image, size);
    img(image)
        .h(px(size))
        .w(px(width))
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
