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

/// `provider`'s mark, `height` high and as wide as its proportions have it: a sprite is scaled
/// by its width and drawn into its bounds, so they keep its shape.
pub fn mark(provider: Provider, height: f32) -> Svg {
    let (drawn, aspect) = match provider {
        Provider::Anthropic => (ANTHROPIC, ANTHROPIC_ASPECT),
        Provider::Google => (GOOGLE, GOOGLE_ASPECT),
    };
    svg()
        .data(drawn)
        .w(px(height * aspect))
        .h(px(height))
        .flex_shrink_0()
}
