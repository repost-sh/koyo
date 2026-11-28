//! Built-in chat provider identities, brand icons, display names, ordering, and visibility.
//! Kept in a cycle-free leaf module so model, settings, menu, shell, and chat can all share it.

use std::sync::{Arc, LazyLock};

use gpui_kit::{Image, ImageFormat, Img, Styled as _, img, px};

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

static ANTIGRAVITY_ICON: LazyLock<Arc<Image>> = LazyLock::new(|| {
    let svg = include_bytes!("chat/antigravity.svg").to_vec();
    Arc::new(Image::from_bytes(ImageFormat::Svg, svg))
});

static GEMINI_ICON: LazyLock<Arc<Image>> = LazyLock::new(|| {
    let svg = include_bytes!("chat/gemini.svg").to_vec();
    Arc::new(Image::from_bytes(ImageFormat::Svg, svg))
});

/// Brand SVG favicon for `provider`, falling back to Claude for unknown or test providers.
pub fn favicon(provider: &str) -> Arc<Image> {
    match provider {
        ANTIGRAVITY => Arc::clone(&ANTIGRAVITY_ICON),
        GEMINI => Arc::clone(&GEMINI_ICON),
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

/// Whether `provider` should appear in menus given `gemini_enabled`.
pub fn is_enabled(provider: &str, gemini_enabled: bool) -> bool {
    provider != GEMINI || gemini_enabled
}

/// Sort rank for `provider`: built-ins follow [`ORDER`], unknown/test providers keep host order.
pub fn display_rank(provider: &str) -> usize {
    ORDER
        .iter()
        .position(|known| *known == provider)
        .unwrap_or(usize::MAX)
}
