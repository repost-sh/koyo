//! Glass in the shell, as Apple's apps have it on macOS 26: the sidebar's foot (`sidebar/foot.rs`),
//! the window's top row (`rails.rs`, `sidebar/address.rs`) and the chat's composer, whose card
//! stands on a pane of glass with a capsule of its own under each of its chips (`Pane`). A shape of glass, a circle or a
//! capsule as high as it is, holds parts side by side: a button with a symbol on it, a button
//! with what GPUI draws on it (the accounts' gauges), or what GPUI draws and hears itself (the
//! spaces' marks). The glass and its buttons are `AppKit`'s (`native/glass.rs`): it draws the
//! symbols, greys out a button that's off, answers the pointer, says a button's tooltip and tells
//! what's pressed or clicked. GPUI draws what's on the glass over it, as an overlay is (`On`),
//! clipped as the page clips where it's laid out. With no glass, before macOS 26 or in a test's
//! window, GPUI draws all of it bare, and hears its buttons itself.

use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::base::ElementExt as _;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::{
    Action, AnyElement, App, Bounds, Div, Element, ElementId, GlobalElementId, InspectorElementId,
    InteractiveElement as _, IntoElement, LayoutId, MouseButton, MouseDownEvent,
    ParentElement as _, Pixels, SharedString, Stateful, StatefulInteractiveElement as _, Style,
    Styled as _, Window, div, px,
};

#[cfg(target_os = "macos")]
use gpui_kit::Entity;

#[cfg(target_os = "macos")]
use crate::native::glass::{Glass, Round, Tone};
use crate::symbol::{Spec, Symbol};

/// What a button on glass does as it's pressed or clicked, with where it's laid out.
pub type Acted = Rc<dyn Fn(Bounds<Pixels>, &mut Window, &mut App)>;

/// How strong what's on a button that's off is, where GPUI draws the button.
const OFF: f32 = 0.35;

/// How far from where it would be cut glass fades out from whole: a shape is never shown cut, so
/// as what clips it closes in, as the window's top row does sliding out with the sidebar, it's
/// gone before the clip's edge reaches it.
const BEFORE_CUT: f32 = 6.;

/// How strongly glass laid out at `bounds` shows inside `clip`: whole while it's at least
/// `BEFORE_CUT` from each of the clip's edges, fading the nearer one gets, and gone where it
/// would be cut.
fn uncut(bounds: Bounds<Pixels>, clip: Bounds<Pixels>) -> f32 {
    let room = [
        bounds.left() - clip.left(),
        bounds.top() - clip.top(),
        clip.right() - bounds.right(),
        clip.bottom() - bounds.bottom(),
    ];
    let nearest = room.into_iter().fold(f32::INFINITY, |least, room| least.min(f32::from(room)));
    (nearest / BEFORE_CUT).clamp(0., 1.)
}

/// How high glass is in the window's top row: the sidebar's toggle, and back, forward and reload.
pub const IN_TOP_ROW: f32 = 32.;

/// What a part shows: a symbol, which `AppKit` draws on glass, or what GPUI draws.
pub enum Face {
    Symbol(Spec),
    Drawn(AnyElement),
}

impl Face {
    /// `symbol`, which `AppKit` draws on glass.
    pub fn symbol(symbol: &Symbol) -> Self {
        Face::Symbol(symbol.spec())
    }
}

/// What a button does: as it's pressed, as one that opens a menu or a panel does, or as it's
/// clicked; what its tooltip says, with the keys of the action it's for; and whether it's on.
pub struct Act {
    tip: SharedString,
    key: Option<Box<dyn Action>>,
    enabled: bool,
    on_press: bool,
    acted: Acted,
}

impl Act {
    /// A button that does `acted` as it's clicked, its tooltip saying `tip`.
    pub fn on_click(
        tip: impl Into<SharedString>,
        acted: impl Fn(Bounds<Pixels>, &mut Window, &mut App) + 'static,
    ) -> Self {
        Act {
            tip: tip.into(),
            key: None,
            enabled: true,
            on_press: false,
            acted: Rc::new(acted),
        }
    }

    /// A button that does `acted` as it's pressed, its tooltip saying `tip`.
    pub fn on_press(
        tip: impl Into<SharedString>,
        acted: impl Fn(Bounds<Pixels>, &mut Window, &mut App) + 'static,
    ) -> Self {
        Act {
            on_press: true,
            ..Act::on_click(tip, acted)
        }
    }

    /// A button that dispatches `action` as it's clicked, its tooltip saying `tip` and the
    /// action's keys.
    pub fn dispatch(tip: impl Into<SharedString>, action: impl Action) -> Self {
        let key = action.boxed_clone();
        let act = Act::on_click(tip, move |_, window, cx| {
            window.dispatch_action(action.boxed_clone(), cx);
        });
        Act {
            key: Some(key),
            ..act
        }
    }

    /// On, or greyed out and deaf while not.
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }
}

/// A part of a shape of glass: as wide as it says, or as what's on it, and as high as the glass;
/// what it shows; what it does, if it's a button; and what a test knows it by.
pub struct Part {
    width: Option<f32>,
    face: Face,
    act: Option<Act>,
    name: Option<&'static str>,
}

impl Part {
    /// A button `width` wide, showing `face`, that does what `act` says.
    pub fn button(width: f32, face: Face, act: Act) -> Self {
        Part {
            width: Some(width),
            face,
            act: Some(act),
            name: None,
        }
    }

    /// What GPUI draws and hears itself, as wide as it is.
    pub fn drawn(face: impl IntoElement) -> Self {
        Part {
            width: None,
            face: Face::Drawn(face.into_any_element()),
            act: None,
            name: None,
        }
    }

    /// Known to a test as `name`.
    pub fn named(mut self, name: &'static str) -> Self {
        self.name = Some(name);
        self
    }
}

/// A shape of glass `id` names, `height` high and as wide as its `parts`, round at its ends, shown
/// as strongly as `faded` says and never cut (`uncut`): `AppKit`'s glass and buttons where there's glass, with what GPUI
/// draws on it over it.
pub fn shape(
    id: impl Into<ElementId>,
    height: f32,
    parts: Vec<Part>,
    faded: f32,
    window: &mut Window,
    cx: &mut App,
) -> Stateful<Div> {
    toned(id.into(), (height, false), parts, faded, window, cx)
}

/// A shape of glass as [`shape`] makes one, over a black page: dark whatever the theme, what GPUI
/// draws on it in white.
pub fn on_black(
    id: impl Into<ElementId>,
    height: f32,
    parts: Vec<Part>,
    window: &mut Window,
    cx: &mut App,
) -> Stateful<Div> {
    toned(id.into(), (height, true), parts, 1., window, cx).text_color(gpui_kit::white())
}

fn toned(
    id: ElementId,
    (height, dark): (f32, bool),
    parts: Vec<Part>,
    faded: f32,
    window: &mut Window,
    cx: &mut App,
) -> Stateful<Div> {
    #[cfg(target_os = "macos")]
    let hosted = {
        let buttons = (parts.iter())
            .map(|part| part.on_glass(window, cx))
            .collect();
        let tone = if dark { Tone::Dark } else { Tone::Window };
        crate::native::glass::glass(id.clone(), (Round::Ends, tone), buttons, window, cx)
    };
    #[cfg(target_os = "macos")]
    let on_glass = hosted.is_some();
    #[cfg(not(target_os = "macos"))]
    let on_glass = false;
    let drawn: Vec<AnyElement> = (parts.into_iter().enumerate())
        .map(|(at, part)| part.laid_out(at, height, on_glass))
        .collect();
    let shape = div()
        .h(px(height))
        .flex_shrink_0()
        .flex()
        .items_center()
        .children(drawn);
    #[cfg(target_os = "macos")]
    let shape = match hosted {
        Some(hosted) => shape.on_children_prepainted(placed(hosted, faded)),
        None => shape,
    };
    #[cfg(not(target_os = "macos"))]
    let _ = (faded, dark, cx);
    shape.id(id)
}

/// Puts `hosted` over the parts laid out, from the first to the last, as strongly as `faded` says
/// and never cut (`uncut`), each button over its part.
#[cfg(target_os = "macos")]
fn placed(
    hosted: Entity<Glass>,
    faded: f32,
) -> impl Fn(Vec<Bounds<Pixels>>, &mut Window, &mut App) + 'static {
    move |parts, window, cx| {
        let (Some(first), Some(last)) = (parts.first(), parts.last()) else {
            return;
        };
        let bounds = Bounds::from_corners(first.origin, last.bottom_right());
        let clip = window.content_mask().bounds;
        let faded = faded * uncut(bounds, clip);
        hosted.update(cx, |glass, _| glass.place(bounds, clip, parts, faded, window));
    }
}

/// What a card that floats over the page stands on: where there's glass, a pane of it rounded by
/// a set radius, with a capsule of glass of its own under each part it raises, as the phone's
/// composer has its chips on glass over its own; with none, before macOS 26 or in a test's
/// window, nothing, and the card draws a ground of its own (`on_glass`). Either way the card is
/// drawn over the page as an overlay is (`On`), and what holds it is drawn with the page, never
/// deferred, or its glass would be stacked over what's drawn on it. The pane is put where the
/// card's laid out, and each raised part puts its capsule where it's laid out as it's drawn. Made
/// anew each time the card is.
pub struct Pane {
    #[cfg(target_os = "macos")]
    hosted: Option<Entity<Glass>>,
    raised: Cell<usize>,
}

impl Pane {
    /// The pane `id` names, rounded `radius` round.
    pub fn new(id: impl Into<ElementId>, radius: f32, window: &mut Window, cx: &mut App) -> Pane {
        #[cfg(target_os = "macos")]
        {
            let round = Round::By(f64::from(radius));
            let hosted =
                crate::native::glass::glass(id, (round, Tone::Window), Vec::new(), window, cx);
            Pane {
                hosted,
                raised: Cell::new(0),
            }
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = (id.into(), radius, window, cx);
            Pane {
                raised: Cell::new(0),
            }
        }
    }

    /// Whether there's glass, which the card stands on with no ground of its own.
    pub fn on_glass(&self) -> bool {
        #[cfg(target_os = "macos")]
        {
            self.hosted.is_some()
        }
        #[cfg(not(target_os = "macos"))]
        {
            false
        }
    }

    /// `part`, on a capsule of glass of its own over the pane where there's glass, as wide and
    /// high as it's laid out.
    pub fn raise(&self, part: impl IntoElement) -> Div {
        let part = div().flex_shrink_0().child(part);
        #[cfg(target_os = "macos")]
        if let Some(hosted) = self.hosted.clone() {
            let at = self.raised.get();
            self.raised.set(at + 1);
            return part.on_prepaint(move |bounds, _, cx| {
                hosted.update(cx, |glass, _| glass.place_capsule(at, bounds));
            });
        }
        part
    }

    /// `card` over the page, and the pane under it where there's glass.
    pub fn under(self, card: impl IntoElement, cx: &mut App) -> Div {
        let held = div().child(On(Some(card.into_any_element())));
        #[cfg(target_os = "macos")]
        if let Some(hosted) = self.hosted {
            let raised = self.raised.get();
            hosted.update(cx, |glass, _| glass.raise(raised));
            return held.on_children_prepainted(placed(hosted, 1.));
        }
        let _ = cx;
        held
    }
}

impl Part {
    /// The button `AppKit` puts on glass for this part, if it's one: its tooltip saying the keys
    /// of the action it's for, as GPUI's tooltip does.
    #[cfg(target_os = "macos")]
    fn on_glass(&self, window: &Window, cx: &App) -> Option<crate::native::glass::Button> {
        let act = self.act.as_ref()?;
        let keys = (act.key.as_deref())
            .and_then(|action| window.highest_precedence_binding_for_action(action))
            .map(|binding| {
                let keys: Vec<String> = (binding.keystrokes().iter())
                    .map(|keystroke| keystroke.display(cx.platform_info().os).to_string())
                    .collect();
                keys.join(" ")
            });
        let tip = match keys {
            Some(keys) => format!("{} ({keys})", act.tip).into(),
            None => act.tip.clone(),
        };
        Some(crate::native::glass::Button {
            symbol: match &self.face {
                Face::Symbol(spec) => Some(*spec),
                Face::Drawn(_) => None,
            },
            tip,
            enabled: act.enabled,
            on_press: act.on_press,
            acted: Rc::clone(&act.acted),
        })
    }

    /// The part, the `at`th of its shape, `height` high: on glass, its symbol is `AppKit`'s and
    /// what GPUI draws is over the glass, deaf where `AppKit`'s button hears it; with none, GPUI
    /// draws all of it and hears its button.
    fn laid_out(self, at: usize, height: f32, on_glass: bool) -> AnyElement {
        let Part {
            width,
            face,
            act,
            name,
        } = self;
        let face = match face {
            Face::Symbol(spec) => (!on_glass).then(|| Symbol::from(spec).into_any_element()),
            Face::Drawn(drawn) if on_glass => Some(On(Some(drawn)).into_any_element()),
            Face::Drawn(drawn) => Some(drawn),
        };
        let part = div()
            .id(("glass-part", at))
            .h(px(height))
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_center()
            .children(face);
        let part = match width {
            Some(width) => part.min_w(px(width)),
            None => part,
        };
        let part = match name {
            Some(name) => part.debug_selector(move || name.to_owned()),
            None => part,
        };
        match act {
            Some(act) if !on_glass => heard(part, act).into_any_element(),
            Some(_) | None => part.into_any_element(),
        }
    }
}

/// `part` as a button GPUI hears, doing what `act` says, its tooltip GPUI's; greyed out and deaf
/// while it's off.
fn heard(part: Stateful<Div>, act: Act) -> Stateful<Div> {
    let Act {
        tip,
        key,
        enabled,
        on_press,
        acted,
    } = act;
    let part = part.tooltip(move |window, cx| {
        let tooltip = Tooltip::new(tip.clone());
        let tooltip = match &key {
            Some(key) => tooltip.action(key.as_ref(), None),
            None => tooltip,
        };
        tooltip.build(window, cx)
    });
    if !enabled {
        return part.opacity(OFF);
    }
    let laid = Rc::new(Cell::new(Bounds::default()));
    let at = Rc::clone(&laid);
    let part = part
        .cursor_pointer()
        .on_prepaint(move |bounds, _, _| laid.set(bounds));
    if on_press {
        part.on_mouse_down(MouseButton::Left, move |_: &MouseDownEvent, window, cx| {
            cx.stop_propagation();
            acted(at.get(), window, cx);
        })
    } else {
        part.on_click(move |_, window, cx| {
            cx.stop_propagation();
            acted(at.get(), window, cx);
        })
    }
}

/// What GPUI draws on glass `AppKit` draws: over the glass, as an overlay is, drawn once the page
/// round it is, where it's laid out, and clipped as the page clips it there.
struct On(Option<AnyElement>);

impl Element for On {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let layout = match self.0.as_mut() {
            Some(drawn) => drawn.request_layout(window, cx),
            None => window.request_layout(Style::default(), [], cx),
        };
        (layout, ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        (): &mut (),
        window: &mut Window,
        _: &mut App,
    ) {
        if let Some(drawn) = self.0.take() {
            let (offset, clip) = (window.element_offset(), window.content_mask());
            window.defer_draw(drawn, offset, 0, Some(clip));
        }
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        (): &mut (),
        (): &mut (),
        _: &mut Window,
        _: &mut App,
    ) {
    }
}
