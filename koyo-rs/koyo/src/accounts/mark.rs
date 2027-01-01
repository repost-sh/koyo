//! Each provider's mark, over its accounts in the panel: a vector drawn in one colour, as the
//! app's own marks are (`ring.rs`, `chat/subagents.rs`), so it's sharp at any scale and takes
//! the colour it's given.

use gpui_kit::{Styled as _, Svg, px, svg};

use super::model::Provider;

/// Anthropic's mark, the "A\" (as Simple Icons draw it), its view cut to the glyph's bounds.
const ANTHROPIC: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 3.541 24 16.918"><path d="M17.3041 3.541h-3.6718l6.696 16.918H24Zm-10.6082 0L0 20.459h3.7442l1.3693-3.5527h7.0052l1.3693 3.5528h3.7442L10.5363 3.5409Zm-.3712 10.2232 2.2914-5.9456 2.2914 5.9456Z"/></svg>"#;
/// Its width over its height: its view's.
const ANTHROPIC_ASPECT: f32 = 24. / 16.918;

/// Google's monochrome "G" mark (Simple Icons geometry), square bounds.
const GOOGLE: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M12.48 10.92v3.28h7.84c-.24 1.84-.853 3.187-1.787 4.133-1.147 1.147-2.933 2.4-6.053 2.4-4.827 0-8.6-3.893-8.6-8.72s3.773-8.72 8.6-8.72c2.6 0 4.507 1.027 5.907 2.347l2.307-2.307C18.747 1.44 16.133 0 12.48 0 5.867 0 .307 5.387.307 12s5.56 12 12.173 12c3.573 0 6.267-1.173 8.373-3.36 2.16-2.16 2.84-5.213 2.84-7.667 0-.76-.053-1.467-.173-2.053H12.48z"/></svg>"#;
const GOOGLE_ASPECT: f32 = 1.0;

/// Grok Build monochrome hex cube mark, square bounds.
const GROK: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 248 248"><path fill-rule="evenodd" d="M221.33 63.14L128.8 9.72C125.83 8 122.16 8 119.19 9.72L26.66 63.14C24.17 64.58 22.62 67.25 22.62 70.14L22.62 177.86C22.62 180.75 24.17 183.42 26.66 184.86L119.2 238.28C122.17 240 125.83 240 128.8 238.28L221.34 184.86C223.83 183.42 225.38 180.75 225.38 177.86L225.38 70.14C225.38 67.25 223.83 64.58 221.34 63.14ZM215.52 74.45L126.19 229.17C125.59 230.21 124 229.79 124 228.58L124 127.27C124 125.25 122.91 123.38 121.16 122.36L33.43 71.71C32.39 71.11 32.81 69.51 34.02 69.51L212.67 69.51C215.21 69.51 216.79 72.26 215.52 74.46Z"/></svg>"#;
const GROK_ASPECT: f32 = 1.0;

/// `provider`'s mark, `height` high and as wide as its proportions have it: a sprite is scaled
/// by its width and drawn into its bounds, so they keep its shape.
pub fn mark(provider: Provider, height: f32) -> Svg {
    let (drawn, aspect) = match provider {
        Provider::Anthropic => (ANTHROPIC, ANTHROPIC_ASPECT),
        Provider::Google => (GOOGLE, GOOGLE_ASPECT),
        Provider::Grok => (GROK, GROK_ASPECT),
    };
    svg()
        .data(drawn)
        .w(px(height * aspect))
        .h(px(height))
        .flex_shrink_0()
}
