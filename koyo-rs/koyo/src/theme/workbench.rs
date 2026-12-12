//! The Editor's themes are the palette's: the companion extension's build makes VS Code's
//! "Koyo Dark" and "Koyo Light" from `koyo-js/koyo-editor/src/palette.json`, which says each
//! colour as the palette here has it. The two can't drift: this holds the file to the palette.

use serde_json::{Value, json};

use super::accent::hex;
use super::{DARK, LIGHT, Palette};

/// `palette` as the file says one.
fn said(palette: Palette) -> Value {
    let colour = |colour| Value::from(hex(colour).to_string());
    json!({
        "card": colour(palette.card),
        "sunken": colour(palette.sunken),
        "raised": colour(palette.raised),
        "hairline": colour(palette.hairline),
        "focus_line": colour(palette.focus_line),
        "wash": colour(palette.wash),
        "faint_wash": colour(palette.faint_wash),
        "wash_line": colour(palette.wash_line),
        "text": colour(palette.text),
        "on_text": colour(palette.on_text),
        "muted": colour(palette.muted),
        "hover": colour(palette.hover),
        "selected": colour(palette.selected),
        "accent": colour(palette.accent),
        "danger": colour(palette.danger),
        "added": colour(palette.added),
        "removed": colour(palette.removed),
        "modified": colour(palette.modified),
        "working": colour(palette.working),
        "code": {
            "comment": colour(palette.code.comment),
            "keyword": colour(palette.code.keyword),
            "string": colour(palette.code.string),
            "number": colour(palette.code.number),
            "function": colour(palette.code.function),
            "kind": colour(palette.code.kind),
            "tag": colour(palette.code.tag),
            "attribute": colour(palette.code.attribute),
        },
    })
}

#[test]
fn the_editors_themes_are_made_from_the_palette() {
    let file: Value = serde_json::from_str(include_str!(concat!(
        env!("KOYO_CHECKOUT"),
        "/koyo-js/koyo-editor/src/palette.json"
    )))
    .expect("the palette's file is JSON");
    assert_eq!(file, json!({ "dark": said(DARK), "light": said(LIGHT) }));
}
