//! The colours the interface is drawn in, drawn from a theme's: its ground and text, its accent,
//! which also marks what's at work and what waits for the person, and its ANSI colours for what a
//! colour says (red for what went wrong, green for what a change added). The Mac's window and the phone's screens take them alike.

use serde::{Deserialize, Serialize};

use super::{Colors, Rgb};

/// A colour, and how much of it covers what's under it, from 0 to 1.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Shade {
    pub rgb: Rgb,
    pub alpha: f32,
}

impl Shade {
    /// `rgb`, solid.
    pub const fn solid(rgb: Rgb) -> Shade {
        Shade { rgb, alpha: 1. }
    }

    /// `rgb`, covering `alpha` of what's under it.
    pub const fn thin(rgb: Rgb, alpha: f32) -> Shade {
        Shade { rgb, alpha }
    }
}

/// The interface's colours under a theme.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Ui {
    /// What what's at work stands on, a terminal's screen as a chat's: the theme's ground.
    pub canvas: Rgb,
    /// What frames the canvas, as the Mac's rails frame its panes: a shade off the ground, darker
    /// in a dark theme and greyer in a light one.
    pub rail: Rgb,
    /// What's raised over the canvas, holding rows: a shade off the ground, lighter in a dark
    /// theme and whiter in a light one.
    pub card: Rgb,
    pub text: Rgb,
    /// Solid, for marks drawn on a `text`-coloured fill: the ground.
    pub on_text: Rgb,
    /// Words that say less.
    pub muted: Shade,
    pub hover: Shade,
    pub selected: Shade,
    /// The line between rows, and round what's raised.
    pub hairline: Shade,
    /// The hairline round what the person is in.
    pub focus_line: Shade,
    /// What stands apart from the text it's in: code inline.
    pub wash: Shade,
    /// Fainter than `wash`, for what's set apart over more room: a code block.
    pub faint_wash: Shade,
    /// The lines round and through what's washed.
    pub wash_line: Shade,
    pub accent: Rgb,
    /// Text on an `accent` fill: the ground or the text, whichever stands out from it more.
    pub on_accent: Rgb,
    /// What a message the person sent stands on: the ground with as much of the
    /// accent in it as `text` still reads on.
    pub bubble: Rgb,
    /// What an answer of the agent's stands on, across from the person's `bubble`: the ground with
    /// as much of the text in it as `wash` lays over it.
    pub answer: Rgb,
    /// Words that say less in a `bubble`, less quiet than `muted` is on the ground.
    pub bubble_muted: Shade,
    /// Errors, and what can't be undone: the theme's red.
    pub danger: Rgb,
    /// What a change added, removed and changed in place: its green, red and yellow.
    pub added: Rgb,
    pub removed: Rgb,
    pub modified: Rgb,
    /// What's at work, a spinner: the theme's accent; and, faded towards the ground, what runs
    /// with no agent.
    pub working: Rgb,
    pub working_faded: Rgb,
    /// What waits for the person, a dot: the theme's accent too, told from what's at work by its
    /// shape.
    pub waiting: Rgb,
    pub code: Code,
}

/// The colours of code by kind of token, from the theme's ANSI colours.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Code {
    pub comment: Rgb,
    pub keyword: Rgb,
    pub string: Rgb,
    pub number: Rgb,
    pub function: Rgb,
    pub kind: Rgb,
    pub tag: Rgb,
    pub attribute: Rgb,
}

const WHITE: Rgb = [0xff; 3];
const BLACK: Rgb = [0; 3];

const RED: usize = 1;
const GREEN: usize = 2;
const YELLOW: usize = 3;
const BLUE: usize = 4;
const MAGENTA: usize = 5;
const CYAN: usize = 6;
const BRIGHT_YELLOW: usize = 11;

impl Ui {
    /// The interface's colours under `colors`, a dark theme's when `dark`.
    pub fn of(colors: &Colors, dark: bool) -> Ui {
        let Colors {
            background: ground,
            foreground: text,
            accent,
            palette,
            ..
        } = *colors;
        let thin = |alpha_dark: f32, alpha_light: f32| {
            Shade::thin(text, if dark { alpha_dark } else { alpha_light })
        };
        let wash = thin(0.1, 0.06);
        Ui {
            canvas: ground,
            rail: if dark {
                mix(ground, BLACK, 0.3)
            } else {
                mix(ground, text, 0.06)
            },
            card: if dark {
                mix(ground, text, 0.06)
            } else {
                mix(ground, WHITE, 0.6)
            },
            text,
            on_text: ground,
            muted: thin(0.55, 0.6),
            hover: thin(0.05, 0.04),
            selected: thin(0.1, 0.07),
            hairline: thin(0.1, 0.1),
            focus_line: thin(0.18, 0.18),
            wash,
            faint_wash: thin(0.04, 0.03),
            wash_line: thin(0.12, 0.12),
            accent,
            on_accent: if contrast(accent, ground) >= contrast(accent, text) {
                ground
            } else {
                text
            },
            bubble: bubble(ground, text, accent),
            answer: mix(ground, text, wash.alpha),
            bubble_muted: Shade::thin(text, 0.75),
            danger: palette[RED],
            added: palette[GREEN],
            removed: palette[RED],
            modified: palette[YELLOW],
            working: accent,
            working_faded: mix(accent, ground, 0.55),
            waiting: accent,
            code: Code {
                comment: mix(text, ground, 0.45),
                keyword: palette[MAGENTA],
                string: palette[GREEN],
                number: palette[YELLOW],
                function: palette[BLUE],
                kind: palette[CYAN],
                tag: palette[RED],
                attribute: palette[BRIGHT_YELLOW],
            },
        }
    }
}

/// The contrast WCAG asks between words and what they stand on.
const READABLE: f32 = 4.5;

/// `ground` with `accent` in it, from half of it down to a fifth, the most `text` reads on. A
/// theme whose text hardly reads on its own ground has the fifth, so its bubble is still told
/// from the ground.
fn bubble(ground: Rgb, text: Rgb, accent: Rgb) -> Rgb {
    let tinted = |twentieths: u8| mix(ground, accent, f32::from(twentieths) / 20.);
    (5..=10)
        .rev()
        .map(tinted)
        .find(|&fill| contrast(fill, text) >= READABLE)
        .unwrap_or_else(|| tinted(4))
}

/// `amount` of the way from `from` to `to`, channel by channel.
pub fn mix(from: Rgb, to: Rgb, amount: f32) -> Rgb {
    let channel = |at: usize| {
        let (from, to) = (f32::from(from[at]), f32::from(to[at]));
        (from + (to - from) * amount).round().clamp(0., 255.) as u8
    };
    [channel(0), channel(1), channel(2)]
}

/// How far apart `a` and `b` stand in lightness, as WCAG measures contrast: 1 to 21.
pub(crate) fn contrast(a: Rgb, b: Rgb) -> f32 {
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// `rgb`'s relative luminance, as WCAG defines it.
fn luminance(rgb: Rgb) -> f32 {
    let linear = |channel: u8| {
        let c = f32::from(channel) / 255.;
        if c <= 0.039_28 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * linear(rgb[0]) + 0.7152 * linear(rgb[1]) + 0.0722 * linear(rgb[2])
}
