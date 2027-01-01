//! Sizes, the palette drawn from the colour theme of the appearance on screen (`koyo_themes`),
//! and the System/Light/Dark preference that picks the appearance.

use gpui_kit::component::native_menu::NativeMenu;
use gpui_kit::component::{ActiveTheme as _, Theme};
use gpui_kit::{Action, App, Hsla, Rgba, Window, WindowAppearance, actions};
use koyo_themes::{Rgb, Shade};
use serde::{Deserialize, Serialize};

use crate::settings;

pub mod card;
pub mod fonts;
pub mod header;
pub mod held;
pub mod hover;
mod kit;
pub mod terminal;
mod text;

/// How tall the top row is: a pane's header's height and a gutter above and below it, so what
/// stands in the row is centred on the same line as the panes' headers.
pub const TITLE_BAR_HEIGHT: f32 = 2. * GUTTER + header::HEIGHT;
pub const TRAFFIC_LIGHT_SIZE: f32 = 14.;
/// How far down the traffic lights are, centred in the top rail, level with its buttons.
pub const TRAFFIC_LIGHTS_TOP: f32 = (TITLE_BAR_HEIGHT - TRAFFIC_LIGHT_SIZE) / 2.;
/// How far in from the window's left edge the first of them is.
pub const TRAFFIC_LIGHTS_LEFT: f32 = 20.;
/// Room left of the top-rail buttons for the traffic lights.
pub const TRAFFIC_LIGHTS_WIDTH: f32 = 88.;
pub const GUTTER: f32 = 8.;
pub const CARD_RADIUS: f32 = 10.;
pub const SIDEBAR_WIDTH: f32 = 260.;
pub const SIDEBAR_MIN_WIDTH: f32 = 200.;
pub const SIDEBAR_MAX_WIDTH: f32 = 480.;
/// How large the Mac draws what it has in the phone's design, both sidebars: this much of the
/// phone's points, as a person sits further from the one than they hold the other.
const OF_THE_PHONES: f32 = 13. / 17.;

/// `points` of the phone's, at the size the Mac draws them, to the nearest half a point.
pub const fn on_mac(points: f32) -> f32 {
    (points * OF_THE_PHONES * 2.).round() / 2.
}

/// The Environment panel's width beside the setup's chat: its scripts' and packages'.
pub const ENVIRONMENT_WIDTH: f32 = 340.;
pub const ENVIRONMENT_MIN_WIDTH: f32 = 240.;
pub const ENVIRONMENT_MAX_WIDTH: f32 = 640.;
/// What the Environment panel leaves of the window for the panes beside it, at its widest.
pub const CHAT_MIN_WIDTH: f32 = 320.;
pub const ROW_HEIGHT: f32 = 30.;
/// How wide a settings page's column grows before it centers in the card.
pub const SETTINGS_PAGE_WIDTH: f32 = 680.;

#[derive(Clone, Copy, Debug)]
pub struct Palette {
    /// The family code is in, which goes wherever colours for it do.
    pub mono: &'static str,
    /// What the window's ground is, round the islands: the theme's rail, a shade off its ground.
    pub rail_tint: Hsla,
    /// The islands, and what floats over them: the theme's ground. A terminal, which paints no
    /// ground of its own, stands on it, so it's the theme's ground exactly, as on a phone.
    pub card: Hsla,
    pub sunken: Hsla,
    pub raised: Hsla,
    pub hairline: Hsla,
    /// A card raised over an island, holding rows, as the phone's lists raise theirs.
    pub rows: Hsla,
    /// The line between two rows of such a card: iOS's own, as on the phone.
    pub separator: Hsla,
    /// What a bar that says how far something has come is filled over: iOS's own fill, as on the
    /// phone.
    pub track: Hsla,
    /// A pull request that's merged: iOS's own purple, as on the phone.
    pub merged: Hsla,
    /// The hairline round the pane of a split the person is in: the theme's text, thicker than
    /// in `hairline`.
    pub focus_line: Hsla,
    /// Laid over an island the person isn't in, fading it: 28% black in the dark appearance,
    /// 10% white in the light, so it fades towards what's round it either way.
    pub away: Hsla,
    /// What a message the person sent stands on: the accent, toned down until the theme's text reads
    /// on it. What's in it is drawn in [`Palette::in_bubble`].
    pub bubble: Hsla,
    /// What an answer of the agent's stands on, a quiet shade off the card.
    pub answer: Hsla,
    /// Words that say less in a `bubble`.
    pub bubble_muted: Hsla,
    /// What stands apart from the text it's in, in a chat and wherever markdown shows: code inline, a
    /// table's head. The theme's text laid thin over the card, so the card shows through it as the
    /// window shows through the card.
    pub wash: Hsla,
    /// Fainter than `wash`, for what's set apart over more room: a code block, a table's body, what
    /// a tool gave back.
    pub faint_wash: Hsla,
    /// The lines round and through what's washed: a code block's edge, a table's rules, a quote's
    /// bar.
    pub wash_line: Hsla,
    pub text: Hsla,
    /// The caret in a field being typed in: the theme's cursor, as a terminal draws it.
    pub caret: Hsla,
    /// Solid, for marks drawn on a `text`-colored fill.
    pub on_text: Hsla,
    pub muted: Hsla,
    pub hover: Hsla,
    pub selected: Hsla,
    /// Switched-on switches, links and what's chosen: the theme's own accent.
    pub accent: Hsla,
    /// Text and marks on an `accent` fill: the theme's ground or its text, whichever stands out
    /// from the accent more.
    pub on_accent: Hsla,
    /// Errors, and what can't be undone.
    pub danger: Hsla,
    /// Lines and files a change added, and the counts of them.
    pub added: Hsla,
    /// Lines and files a change removed.
    pub removed: Hsla,
    /// Files changed in place.
    pub modified: Hsla,
    /// What's at work: the spinner on a chat's tab, its project's row and its space's mark. The
    /// theme's accent.
    pub working: Hsla,
    /// What runs in the background with no agent at it: `working`, faded.
    pub working_faded: Hsla,
    /// What waits for the person: the dot on a tab's row, its project's row and its space's
    /// mark. The theme's accent, a dot where what's at work is a spinner, apart from the red of
    /// what went wrong.
    pub waiting: Hsla,
    /// The colours of code by kind of token.
    pub code: Code,
}

impl Palette {
    /// The colours of what stands in a `bubble`, where the accent would be lost on itself: links and
    /// what's chosen in the text's colour, and quieter words less quiet than on the card.
    pub fn in_bubble(self) -> Palette {
        Palette {
            card: self.bubble,
            muted: self.bubble_muted,
            accent: self.text,
            ..self
        }
    }

    /// The fade laid over a pane the person isn't in, `strength` times as strong as `away`.
    pub fn away_by(self, strength: f32) -> Hsla {
        Hsla { a: (self.away.a * strength).min(1.), ..self.away }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Code {
    pub comment: Hsla,
    pub keyword: Hsla,
    pub string: Hsla,
    pub number: Hsla,
    pub function: Hsla,
    pub kind: Hsla,
    pub tag: Hsla,
    pub attribute: Hsla,
}

pub const fn gray(lightness: f32, alpha: f32) -> Hsla {
    Hsla {
        h: 0.,
        s: 0.,
        l: lightness,
        a: alpha,
    }
}

/// The palette of `theme`, code in `mono`.
pub fn palette_of(theme: &koyo_themes::Theme, mono: &'static str) -> Palette {
    let ui = theme.ui();
    let dark = theme.dark;
    let code = ui.code;
    Palette {
        mono,
        rail_tint: solid(ui.rail),
        card: solid(ui.canvas),
        sunken: gray(0., if dark { 0.2 } else { 0.03 }),
        raised: thin(ui.text, 0.05),
        hairline: shade(ui.hairline),
        rows: solid(ui.card),
        separator: gray(if dark { 1. } else { 0. }, 0.19),
        track: thin([0x78, 0x78, 0x80], if dark { 0.36 } else { 0.2 }),
        merged: solid(if dark { [0xDB, 0x34, 0xF2] } else { [0xCB, 0x30, 0xE0] }),
        focus_line: shade(ui.focus_line),
        away: if dark { gray(0., 0.28) } else { gray(1., 0.1) },
        bubble: solid(ui.bubble),
        answer: solid(ui.answer),
        bubble_muted: shade(ui.bubble_muted),
        wash: shade(ui.wash),
        faint_wash: shade(ui.faint_wash),
        wash_line: shade(ui.wash_line),
        text: solid(ui.text),
        caret: solid(theme.colors.cursor),
        on_text: solid(ui.on_text),
        muted: shade(ui.muted),
        hover: shade(ui.hover),
        selected: shade(ui.selected),
        accent: solid(ui.accent),
        on_accent: solid(ui.on_accent),
        danger: solid(ui.danger),
        added: solid(ui.added),
        removed: solid(ui.removed),
        modified: solid(ui.modified),
        working: solid(ui.working),
        working_faded: solid(ui.working_faded),
        waiting: solid(ui.waiting),
        code: Code {
            comment: solid(code.comment),
            keyword: solid(code.keyword),
            string: solid(code.string),
            number: solid(code.number),
            function: solid(code.function),
            kind: solid(code.kind),
            tag: solid(code.tag),
            attribute: solid(code.attribute),
        },
    }
}

/// `rgb`, solid.
pub fn solid(rgb: Rgb) -> Hsla {
    thin(rgb, 1.)
}

/// `rgb`, covering `alpha` of what's under it.
pub fn thin([r, g, b]: Rgb, alpha: f32) -> Hsla {
    let channel = |value: u8| f32::from(value) / 255.;
    Rgba {
        r: channel(r),
        g: channel(g),
        b: channel(b),
        a: alpha,
    }
    .into()
}

fn shade(shade: Shade) -> Hsla {
    thin(shade.rgb, shade.alpha)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ThemePreference {
    #[default]
    System,
    Light,
    Dark,
}

impl ThemePreference {
    pub const ALL: [ThemePreference; 3] = [
        ThemePreference::System,
        ThemePreference::Light,
        ThemePreference::Dark,
    ];

    fn next(self) -> Self {
        match self {
            ThemePreference::System => ThemePreference::Light,
            ThemePreference::Light => ThemePreference::Dark,
            ThemePreference::Dark => ThemePreference::System,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            ThemePreference::System => "System",
            ThemePreference::Light => "Light",
            ThemePreference::Dark => "Dark",
        }
    }

    pub fn action(self) -> Box<dyn Action> {
        match self {
            ThemePreference::System => Box::new(UseSystemTheme),
            ThemePreference::Light => Box::new(UseLightTheme),
            ThemePreference::Dark => Box::new(UseDarkTheme),
        }
    }

    /// System, Light and Dark, with `self` checked.
    pub fn menu(self) -> NativeMenu {
        ThemePreference::ALL
            .into_iter()
            .fold(NativeMenu::new(), |menu, option| {
                menu.menu_with_check(option.label(), option == self, option.action())
            })
    }

    fn forced_appearance(self) -> Option<WindowAppearance> {
        match self {
            ThemePreference::System => None,
            ThemePreference::Light => Some(WindowAppearance::Light),
            ThemePreference::Dark => Some(WindowAppearance::Dark),
        }
    }
}

actions!(
    theme,
    [CycleTheme, UseSystemTheme, UseLightTheme, UseDarkTheme]
);

pub fn init(cx: &mut App) {
    fonts::init(cx);
    cx.on_action(|_: &CycleTheme, cx| set_preference(preference(cx).next(), cx));
    cx.on_action(|_: &UseSystemTheme, cx| set_preference(ThemePreference::System, cx));
    cx.on_action(|_: &UseLightTheme, cx| set_preference(ThemePreference::Light, cx));
    cx.on_action(|_: &UseDarkTheme, cx| set_preference(ThemePreference::Dark, cx));
    cx.on_action(|settings::PickTheme(theme): &settings::PickTheme, cx| {
        settings::update(cx, |settings| settings.themes.pick(theme));
    });
    kit::follow(cx);
    set_preference(settings::get(cx).appearance, cx);
    text::init(cx);
}

/// Keeps the theme on the window's appearance: the forced one while a preference forces
/// it, the system's otherwise. gpui only reports appearance changes per window.
pub fn follow_window_appearance(window: &Window) {
    window
        .observe_window_appearance(|window, cx| Theme::sync_system_appearance(Some(window), cx))
        .detach();
}

/// The palette of the appearance on screen: its theme's, as the settings pick it.
pub fn palette(cx: &App) -> Palette {
    let themes = &settings::get(cx).themes;
    let theme = themes.theme(cx.theme().mode.is_dark());
    palette_of(theme, fonts::code(cx))
}

/// The colour theme of the appearance on screen.
pub fn current(cx: &App) -> &'static koyo_themes::Theme {
    settings::get(cx).themes.theme(cx.theme().mode.is_dark())
}

pub fn preference(cx: &App) -> ThemePreference {
    settings::get(cx).appearance
}

/// Forcing the native appearance too keeps the window frame on the theme.
fn set_preference(preference: ThemePreference, cx: &mut App) {
    settings::update(cx, |settings| settings.appearance = preference);
    let forced = preference.forced_appearance();
    cx.set_window_appearance(forced);
    Theme::change(forced.unwrap_or_else(|| cx.window_appearance()), None, cx);
}
