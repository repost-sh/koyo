//! `Theme`: the app's theme, which every terminal's program is told. Its colours are a terminal's
//! defaults, which answer OSC 4, 10, 11 and 12 queries, and `dark` answers CSI ? 996 n and is
//! reported to a program that asked to hear of changes (mode 2031). New shells get it as
//! `COLORFGBG` too.

pub use koyo_themes::Colors;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Theme {
    pub colors: Colors,
    pub dark: bool,
}
