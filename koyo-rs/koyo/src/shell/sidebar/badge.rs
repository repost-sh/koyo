//! A tab's badge at the head of its row in the sidebar, drawn as the phone and the Mac's own app
//! draw a session's (`koyo-swift/KoyoKit/Sources/KoyoKit/Design/SessionBadge.swift`): a face
//! wider than it's tall, rounded by a third of its height, lit at the top down to its middle, a
//! dark edge round it and a light just inside that, brightest at the top; on it a terminal's
//! prompt, `>_`, stroked in green with round ends, or, on white, a chat's agent's mark. A tab of
//! several panes has a card stacked behind its badge, peeking over its top. What's neither a
//! terminal nor a chat, a page, a file, New Tab, shows its icon on a terminal's face.
//!
//! GPUI rounds a corner as a circle does, where the phone rounds it continuously: at this size
//! the two are a fraction of a point apart.

use gpui_kit::{
    AnyElement, App, BorderStyle, Bounds, ContentMask, Div, Hsla, IntoElement, ParentElement as _,
    PathBuilder, Pixels, Styled as _, Window, canvas, div, fill, linear_color_stop,
    linear_gradient, point, px, quad, size, white,
};
use koyo_themes::Ui;

use super::Look;
use crate::model::PaneKind;
use crate::shell::Face;
use crate::symbol::symbol;
use crate::theme::{gray, solid, thin};

/// The badge's size. SpaceXSI's chat badge is wider, as wide as its mark needs (`width_of`).
pub(super) const WIDTH: f32 = 28.;
const HEIGHT: f32 = 22.;
/// How round its corners are, as a share of its height.
const ROUNDED: f32 = 0.32;
/// How wide its dark edge is, and the light just inside it.
const EDGE: f32 = 0.7;
const RIM: f32 = 0.5;
/// How far down the light inside the edge has dimmed to its middle shade, and how far down the
/// face its own light reaches, as shares of the height.
const RIM_FALL: f32 = 0.3;
const LIGHT_FALL: f32 = 0.5;
/// The prompt's line, as a share of the badge's height, drawn in round marks this far apart
/// along it, in points: near enough that their edges read as one line's, with round ends and a
/// round point, as the spinner's ring is drawn (`chat/spinner.rs`).
const LINE: f32 = 0.058;
const STEP: f32 = 0.25;
/// The prompt, `>_`, as strokes across the face, in shares of its width and height: the
/// chevron's two, from a third of the way in to its point at the middle and back, then the
/// underscore along the chevron's foot.
const PROMPT: [[(f32, f32); 2]; 3] = [
    [(0.34, 0.31), (0.50, 0.4925)],
    [(0.50, 0.4925), (0.34, 0.675)],
    [(0.55, 0.675), (0.68, 0.675)],
];
/// A chat's agent's mark, as a share of the badge's height; the icon of what's neither a chat nor
/// a terminal, in points.
const MARK: f32 = 0.62;
const ICON: f32 = 13.;
/// The card behind the badge of a tab of several panes: how large, and how far up from the
/// badge's middle, as shares of its size and height.
const CARD: f32 = 0.86;
const CARD_UP: f32 = 0.2;
/// How white a chat's face's card behind it is, and the dark of a chat's face's edge.
const CHAT_CARD: f32 = 0.85;
const CHAT_EDGE: Hsla = gray(0., 0.12);
/// How strong the icon of what's neither a chat nor a terminal is, as a share of the text's.
const ICON_STRENGTH: f32 = 0.75;

/// The shades a terminal's badge is drawn in: the light at the top of its face and the face's own
/// shade, its dark edge, the light inside that at its top, its middle and its bottom, and the
/// prompt.
#[derive(Clone, Copy)]
pub(crate) struct Shades {
    top: Hsla,
    face: Hsla,
    edge: Hsla,
    rim: [Hsla; 3],
    prompt: Hsla,
}

impl Shades {
    /// The shades under the theme whose colours are `ui`, as the phone takes them
    /// (`koyo-swift/KoyoKit/Sources/KoyoKit/Design/Palette.swift`): the card mixed toward the
    /// text for the face and its lights, the rail for its edge, and the theme's green for the
    /// prompt.
    pub(super) fn of(ui: &Ui) -> Shades {
        let toward = |amount: f32| solid(ui.card).blend(thin(ui.text, amount));
        Shades {
            top: toward(0.22),
            face: toward(0.06),
            edge: solid(ui.rail),
            rim: [toward(0.36), toward(0.16), toward(0.11)],
            prompt: solid(ui.added),
        }
    }
}

/// What a badge's face is: a terminal's, with its prompt; a chat's, white; or what's neither's,
/// a terminal's face with the icon on it.
#[derive(Clone, Copy)]
enum Kind {
    Terminal,
    Chat,
    Plain,
}

/// How wide `face`'s badge is. SpaceXSI's mark keeps the square mark's side room and grows the
/// badge to the mark's width.
pub(super) fn width_of(face: &Face) -> f32 {
    if face.kind != PaneKind::Chat {
        return WIDTH;
    }
    let mark = HEIGHT * MARK;
    let mark_width = face
        .favicon
        .as_ref()
        .map_or(mark, |image| crate::providers::favicon_width(image, mark));
    WIDTH.max(mark_width + WIDTH - mark)
}

/// The badge of `face`, its tab's first pane's, with a card stacked behind it while the tab has
/// several (`stacked`).
pub(super) fn of(face: &Face, stacked: bool, look: Look) -> Div {
    match face.kind {
        PaneKind::Terminal | PaneKind::TerminalGroup => {
            badge(Kind::Terminal, None, stacked, look, WIDTH)
        }
        PaneKind::Chat => badge(
            Kind::Chat,
            Some(face.glyph(HEIGHT * MARK)),
            stacked,
            look,
            width_of(face),
        ),
        PaneKind::Browser
        | PaneKind::Editor
        | PaneKind::Viewer
        | PaneKind::Desktop
        | PaneKind::Device
        | PaneKind::Launcher => badge(Kind::Plain, Some(face.glyph(ICON)), stacked, look, WIDTH),
    }
}

/// The badge of a row that's no pane's, the Apple symbol `glyph` on a terminal's face: New Tab's,
/// the Settings tab's.
pub(super) fn plain(glyph: &'static str, look: Look) -> Div {
    badge(
        Kind::Plain,
        Some(symbol(glyph, ICON).into_any_element()),
        false,
        look,
        WIDTH,
    )
}

/// A badge whose face is `kind`, `glyph` on it, a card behind it when `stacked`.
fn badge(kind: Kind, glyph: Option<AnyElement>, stacked: bool, look: Look, width: f32) -> Div {
    let shades = look.face;
    let paint = move |bounds: Bounds<Pixels>, (), window: &mut Window, _: &mut App| {
        if stacked {
            card(behind(bounds), kind, shades, window);
        }
        face(bounds, kind, shades, window);
        if let Kind::Terminal = kind {
            prompt(bounds, shades.prompt, window);
        }
    };
    div()
        .relative()
        .w(px(width))
        .h(px(HEIGHT))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .text_color(look.p.text.opacity(ICON_STRENGTH))
        .child(canvas(|_, _, _| (), paint).absolute().inset_0())
        .children(glyph)
}

/// How round a face as high as `bounds` is at its corners.
fn radius(bounds: Bounds<Pixels>) -> Pixels {
    bounds.size.height * ROUNDED
}

/// The face filling `bounds`: a chat's white, its edge dark; a terminal's lit at the top, its
/// edge and the light inside it.
fn face(bounds: Bounds<Pixels>, kind: Kind, shades: Shades, window: &mut Window) {
    let corners = radius(bounds);
    match kind {
        Kind::Chat => {
            let face = quad(bounds, corners, white(), px(EDGE), CHAT_EDGE, BorderStyle::Solid);
            window.paint_quad(face);
        }
        Kind::Terminal | Kind::Plain => {
            let top = linear_color_stop(shades.top, 0.);
            let lit = linear_gradient(180., top, linear_color_stop(shades.face, LIGHT_FALL));
            window.paint_quad(fill(bounds, lit).corner_radii(corners));
            edged(bounds, shades, window);
        }
    }
}

/// The card behind the face of a tab of several panes, filling `bounds`: a chat's nearly white,
/// its edge dark; a terminal's in the face's own shade, edged as the face is.
fn card(bounds: Bounds<Pixels>, kind: Kind, shades: Shades, window: &mut Window) {
    let corners = radius(bounds);
    match kind {
        Kind::Chat => {
            let card = white().opacity(CHAT_CARD);
            let card = quad(bounds, corners, card, px(EDGE), CHAT_EDGE, BorderStyle::Solid);
            window.paint_quad(card);
        }
        Kind::Terminal | Kind::Plain => {
            window.paint_quad(fill(bounds, shades.face).corner_radii(corners));
            edged(bounds, shades, window);
        }
    }
}

/// Where the card behind a face filling `bounds` is: smaller, and moved up so it peeks over the
/// face's top.
fn behind(bounds: Bounds<Pixels>) -> Bounds<Pixels> {
    let middle = bounds.center() - point(px(0.), bounds.size.height * CARD_UP);
    let card = size(bounds.size.width * CARD, bounds.size.height * CARD);
    Bounds::centered_at(middle, card)
}

/// The dark edge just inside `bounds`, and the light just inside that: brightest at the top,
/// dimming to its middle shade a little way down and to its bottom shade at the foot.
fn edged(bounds: Bounds<Pixels>, shades: Shades, window: &mut Window) {
    let corners = radius(bounds);
    let none = Hsla::transparent_black();
    let edge = quad(bounds, corners, none, px(EDGE), shades.edge, BorderStyle::Solid);
    window.paint_quad(edge);
    let rim = bounds.dilate(px(-EDGE));
    let line = rim.dilate(px(-RIM / 2.));
    let outline = || rounded(line, corners - px(EDGE + RIM / 2.)).build().ok();
    let [top, middle, bottom] = shades.rim;
    let fall = rim.size.height * RIM_FALL;
    let reach = rim.dilate(px(1.));
    let upper = Bounds::new(reach.origin, size(reach.size.width, fall + px(1.)));
    let lower = Bounds::from_corners(upper.bottom_left(), reach.bottom_right());
    let lit = linear_gradient(180., linear_color_stop(top, 0.), linear_color_stop(middle, RIM_FALL));
    let dim = linear_gradient(180., linear_color_stop(middle, RIM_FALL), linear_color_stop(bottom, 1.));
    for (part, shade) in [(upper, lit), (lower, dim)] {
        if let Some(outline) = outline() {
            let mask = ContentMask { bounds: part };
            window.with_content_mask(Some(mask), |window| window.paint_path(outline, shade));
        }
    }
}

/// A line round `bounds`, its corners rounded `corners` round, `RIM` wide.
fn rounded(bounds: Bounds<Pixels>, corners: Pixels) -> PathBuilder {
    let (left, top) = (bounds.left(), bounds.top());
    let (right, bottom) = (bounds.right(), bounds.bottom());
    let arc = point(corners, corners);
    let mut path = PathBuilder::stroke(px(RIM));
    path.move_to(point(left + corners, top));
    path.line_to(point(right - corners, top));
    path.arc_to(arc, px(0.), false, true, point(right, top + corners));
    path.line_to(point(right, bottom - corners));
    path.arc_to(arc, px(0.), false, true, point(right - corners, bottom));
    path.line_to(point(left + corners, bottom));
    path.arc_to(arc, px(0.), false, true, point(left, bottom - corners));
    path.line_to(point(left, top + corners));
    path.arc_to(arc, px(0.), false, true, point(left + corners, top));
    path.close();
    path
}

/// A terminal's prompt, `>_`, across the face filling `bounds`, in `colour`: each stroke a run
/// of round marks as wide as its line.
fn prompt(bounds: Bounds<Pixels>, colour: Hsla, window: &mut Window) {
    let (width, height) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
    let line = px(height * LINE);
    let at = |(x, y): (f32, f32)| (width * x, height * y);
    for [from, to] in PROMPT {
        let ((x0, y0), (x1, y1)) = (at(from), at(to));
        let count = ((x1 - x0).hypot(y1 - y0) / STEP).ceil().max(1.);
        for step in 0..=count as usize {
            let along = step as f32 / count;
            let middle = point(px(x0 + (x1 - x0) * along), px(y0 + (y1 - y0) * along));
            let mark = Bounds::centered_at(bounds.origin + middle, size(line, line));
            window.paint_quad(fill(mark, colour).corner_radii(line / 2.));
        }
    }
}

