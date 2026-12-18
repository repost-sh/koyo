//! How what flies over the app's windows looks, at whatever size it has on its way, measured from
//! the recording the feature follows: a tab's card, its panes' icons and titles along a head over
//! an inset picture of the tab, which shrinks to its head alone at a row's size; a project's chip,
//! its name; and a window's picture, scaled whole from its top and cut at its foot, with the
//! corners and traffic lights macOS draws a window with, which the renderer doesn't have
//! (`pictures/window.rs`).

use std::rc::Rc;

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, Hsla, IntoElement, ObjectFit, ParentElement as _, Pixels, SharedString, Size,
    Styled as _, div, px, rgb, surface,
};
use objc2_core_foundation::CFRetained;
use objc2_core_video::CVPixelBuffer;

use crate::shell::tab_face::Face;
use crate::theme::{self, Palette};

/// A card's head, its panes' icons and titles.
pub(in crate::shell) const HEAD: f32 = 35.;
/// A card's size, square.
pub(in crate::shell) const CARD: Size<Pixels> = Size {
    width: px(212.),
    height: px(212.),
};
/// How round a card's corners are.
pub(in crate::shell) const CARD_CORNERS: f32 = 12.;
/// How round a window's corners are, as macOS 26 draws a window whose content fills it.
pub(in crate::shell) const WINDOW_CORNERS: f32 = 16.;
/// How far in from a card's sides and foot its picture is, and how round its corners are.
const BEZEL: f32 = 4.;
const PICTURE_CORNERS: f32 = 6.;
/// An icon's badge in a card's head, and how round its corners are.
const BADGE: f32 = 22.;
const BADGE_CORNERS: f32 = 6.;
/// The traffic lights: each one's width, and how far apart they are, middle to middle.
const LIGHT: f32 = 12.;
const LIGHTS_APART: f32 = 20.;
/// The traffic lights' colours, close, minimize and zoom, as macOS draws them in the window in
/// front, and the grey it draws each in a window behind.
const LIGHTS: [u32; 3] = [0x00ff_5f57, 0x00fe_bc2e, 0x0028_c840];
const LIGHT_BEHIND: u32 = 0x004d_4d50;

/// Which traffic lights a window shows in its corner.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::shell) enum Lights {
    /// In colour: the window in front.
    Front,
    /// In grey: a window behind.
    Behind,
    /// None: faded away, or in the bar `AppKit` drops from the top in full screen.
    None,
}

/// What flies.
#[derive(Clone)]
pub(in crate::shell) enum Look {
    /// A tab in hand: its panes' faces, over its picture once it has one (`pictures.rs`).
    Card {
        faces: Rc<[Face]>,
        picture: Option<CFRetained<CVPixelBuffer>>,
    },
    /// A project in hand, by its name.
    Chip(SharedString),
    /// A window's picture, the window `size` large, with the traffic lights it shows.
    Window {
        picture: CFRetained<CVPixelBuffer>,
        size: Size<Pixels>,
        lights: Lights,
    },
}

/// How a look is drawn at a moment of its flight: its size, how round its corners are, and how
/// much of a card's picture shows, from none to all.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::shell) struct Shape {
    pub size: Size<Pixels>,
    pub corners: f32,
    pub picture: f32,
}

impl Look {
    /// It drawn as `shape` has it.
    pub fn drawn(&self, shape: Shape, p: Palette) -> AnyElement {
        match self {
            Look::Card { faces, picture } => card(faces, picture.clone(), shape, p),
            Look::Chip(name) => chip(name.clone(), shape, p),
            Look::Window {
                picture,
                size,
                lights,
            } => window(picture.clone(), *size, (*lights, p), shape),
        }
    }
}

/// A tab's card as `shape` has it: its head along the top, its picture inset under it, which a
/// row's size leaves no room for.
fn card(
    faces: &[Face],
    picture: Option<CFRetained<CVPixelBuffer>>,
    shape: Shape,
    p: Palette,
) -> AnyElement {
    let head = (faces.iter()).map(|face| {
        let badge = div()
            .size(px(BADGE))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(BADGE_CORNERS))
            .bg(p.hover)
            .child(face.icon(14.));
        div()
            .min_w_0()
            .flex()
            .items_center()
            .gap_2()
            .child(badge)
            .child(face.label("flight-card", p).flex_grow(1.))
    });
    let head = div()
        .h(px(HEAD).min(shape.size.height))
        .flex_none()
        .px_2()
        .flex()
        .items_center()
        .gap_3()
        .overflow_hidden()
        .children(head);
    let shown = picture.map(|picture| {
        div()
            .size_full()
            .rounded(px(PICTURE_CORNERS))
            .overflow_hidden()
            .bg(p.sunken)
            .opacity(shape.picture)
            .child(surface(picture).object_fit(ObjectFit::Cover).size_full())
    });
    let body = div()
        .flex_1()
        .min_h_0()
        .px(px(BEZEL))
        .pb(px(BEZEL))
        .children(shown);
    framed(shape, p)
        .flex()
        .flex_col()
        .child(head)
        .child(body)
        .into_any_element()
}

/// A project's chip as `shape` has it: its name.
fn chip(name: SharedString, shape: Shape, p: Palette) -> AnyElement {
    framed(shape, p)
        .px_3()
        .flex()
        .items_center()
        .child(name)
        .into_any_element()
}

/// What a card and a chip are on, as `shape` has it: the app's cards' colour, solid, as what
/// floats over the desktop has no blurred glass under it for their tint to read on
/// (`Palette::floating`), rounded and edged as they are, with a deep shadow.
fn framed(shape: Shape, p: Palette) -> gpui_kit::Div {
    div()
        .w(shape.size.width)
        .h(shape.size.height)
        .rounded(px(shape.corners))
        .border_1()
        .border_color(p.hairline)
        .bg(p.floating())
        .shadow_2xl()
        .overflow_hidden()
        .text_sm()
        .text_color(p.text)
}

/// A window's picture as `shape` has it, the window `full` large: scaled whole by the shape's
/// width from its top, its foot cut where the shape is less high than that, its traffic lights
/// over it as large; on the cards' colour, solid, where the window's glass would show the
/// desktop through unblurred.
fn window(
    picture: CFRetained<CVPixelBuffer>,
    full: Size<Pixels>,
    (lights, p): (Lights, Palette),
    shape: Shape,
) -> AnyElement {
    let scale = shape.size.width / full.width;
    let light = |at: usize, colour: u32| {
        let inset = (theme::TRAFFIC_LIGHT_SIZE - LIGHT) / 2.;
        let left = theme::TRAFFIC_LIGHTS_LEFT + inset + LIGHTS_APART * at as f32;
        let top = theme::TRAFFIC_LIGHTS_TOP + inset;
        div()
            .absolute()
            .left(px(left * scale))
            .top(px(top * scale))
            .size(px(LIGHT * scale))
            .rounded_full()
            .bg(Hsla::from(rgb(colour)))
    };
    let colours = match lights {
        Lights::Front => Some(LIGHTS),
        Lights::Behind => Some([LIGHT_BEHIND; 3]),
        Lights::None => None,
    };
    let picture = surface(picture)
        .object_fit(ObjectFit::Fill)
        .absolute()
        .top_0()
        .left_0()
        .w(shape.size.width)
        .h(full.height * scale);
    div()
        .w(shape.size.width)
        .h(shape.size.height)
        .relative()
        .rounded(px(shape.corners))
        .bg(p.floating())
        .shadow_2xl()
        .overflow_hidden()
        .child(picture)
        .when_some(colours, |window, colours| {
            window.children((colours.iter().enumerate()).map(|(at, colour)| light(at, *colour)))
        })
        .into_any_element()
}
