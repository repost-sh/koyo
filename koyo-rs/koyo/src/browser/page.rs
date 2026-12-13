//! The page itself, as an element: its views placed in a native surface of the window's
//! composition, at the pane's size (or, in responsive mode, at the size chosen, scaled to fit
//! and centred), and a press on it heard on its way there. The page counts as on screen while
//! the element is drawn with no notice over it, painted yet or not (`Shown`, in its state): a
//! pane that isn't drawn takes its page out of sight, unless an agent is using it
//! (`view/sight.rs`).

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, Bounds, Context, Corners, DispatchPhase, Div, Element, ElementId, Entity, GlobalElementId,
    Hitbox, HitboxBehavior, Hsla, InspectorElementId, InteractiveElement as _, LayoutId,
    MouseDownEvent, ParentElement as _, Pixels, Stateful, Style, Styled as _, Window, div, fill,
    px, relative, white,
};

use super::input::{self, cursor_style};
use super::pointer;
use super::responsive::Grip;
use super::toolbar;
use super::view::BrowserView;
use super::view::sight::Shown;
use crate::responsive::{self, grips};
use crate::theme::{self, Palette};

pub struct PageSurface {
    pub view: Entity<BrowserView>,
    /// Whether a notice covers the page, which then isn't drawn, and so counts as out of
    /// sight: the engine stops painting it.
    pub covered: bool,
    pub palette: Palette,
}

/// The island the page is on where the element is drawn, as it was when last prepainted around
/// it. A frame that builds the page again and not the shell draws the shell from the frame
/// before, the island where it was, and prepaints the page alone, outside any island: there the
/// page is on the island it last saw. Kept with the element, so a page drawn somewhere else, full
/// screen, starts on none.
#[derive(Default)]
struct Island(Option<Bounds<Pixels>>);

/// Where the page shows in the element, and what's there to point at.
pub struct Placed {
    hitbox: Hitbox,
    /// The page's bounds in the window: the element's, or in responsive mode the page's
    /// scaled and centred in it.
    shown: Bounds<Pixels>,
    responsive: bool,
    grips: Vec<(Grip, Hitbox)>,
    /// Whether the host has the page open.
    open: bool,
    /// The page's native view, placed there, while the page is open with no notice over it.
    #[cfg(all(target_os = "macos", not(test)))]
    native: Option<Entity<super::native::Kept>>,
}

impl Element for PageSurface {
    type RequestLayoutState = ();
    type PrepaintState = Placed;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        style.size.height = relative(1.).into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        (): &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Placed {
        let scale = window.scale_factor();
        let (laid, responsive, free, placed, pane, mut open) = {
            let view = self.view.read(cx);
            let mode = view.responsive.mode.as_ref();
            let laid = view.lay_out(bounds, scale);
            let placed = view.is_placed(&laid, bounds.size, scale);
            let free = mode.is_some_and(|mode| mode.device.is_none());
            (laid, mode.is_some(), free, placed, view.pane, view.is_open(cx))
        };
        let shown = laid.1;
        let rounded = Self::rounded(pane, shown, window, cx);
        if self.view.read(cx).rounded != rounded {
            self.view.update(cx, |view, _| view.rounded = rounded);
        }
        if !self.covered {
            self.note_shown(pane, window, cx);
        }
        if !placed {
            self.view.update(cx, |view, cx| {
                view.place_page(laid, bounds.size, window, cx);
            });
            open = self.view.read(cx).is_open(cx);
        }
        let hitbox = window.insert_hitbox(shown, HitboxBehavior::Normal);
        #[cfg(debug_assertions)]
        crate::marks::note(format!("page-{pane}"), shown, window);
        let grips = if free {
            grips::hitboxes(shown, window)
        } else {
            Vec::new()
        };
        Placed {
            hitbox,
            shown,
            responsive,
            grips,
            open,
            #[cfg(all(target_os = "macos", not(test)))]
            native: (open && !self.covered)
                .then(|| self.place_native(pane, shown, rounded, window, cx)),
        }
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        (): &mut (),
        placed: &mut Placed,
        window: &mut Window,
        cx: &mut App,
    ) {
        let (hitbox, bounds) = (&placed.hitbox, placed.shown);
        let (canvas, rounded) = {
            let view = self.view.read(cx);
            (view.canvas_behind(), view.rounded)
        };
        if placed.responsive {
            let p = self.palette;
            let page = if canvas.is_none() { p.card } else { white() };
            responsive::paint_outline(bounds, p, window);
            paint_behind(bounds, page, rounded, window);
            let held = (self.view.read(cx).responsive.drag.as_ref()).map(|drag| drag.grip);
            grips::paint(&placed.grips, held, &self.view, p, window);
        } else if let Some(canvas) = canvas {
            paint_behind(bounds, canvas, rounded, window);
        }
        self.view.read(cx).paint_stand_in(bounds, window, cx);
        let open = placed.open;
        let cursor = self.view.read(cx).cursor;
        #[cfg(all(target_os = "macos", not(test)))]
        if let Some(native) = placed.native.as_ref().map(Entity::downgrade) {
            window.on_mouse_event(move |_: &gpui_kit::MouseMoveEvent, phase, window, cx| {
                let resizing = phase == DispatchPhase::Capture
                    && cx.has_active_drag()
                    && (native.upgrade()).is_some_and(|native| {
                        (native.read(cx).0.as_ref())
                            .is_some_and(super::native::NativePage::resizing)
                    });
                if resizing {
                    crate::native::window::draw_in_transaction(window);
                }
            });
        }
        if open {
            window.set_cursor_style(cursor_style(cursor), hitbox);
        }
        self.listen(bounds, window);
    }
}

impl PageSurface {
    /// The page is drawn with no notice over it: its state says so for as long as it is
    /// (`Shown`), and its sight is told as it changes. As the page is prepainted, which it is for
    /// every frame it's drawn in, whether or not its view was built again, and before its
    /// picture is painted in its place (`stand_in.rs`).
    fn note_shown(&self, pane: koyo_browser_ipc::PaneId, window: &mut Window, cx: &mut App) {
        let key = ElementId::NamedInteger("browser-page-view".into(), pane);
        let owner = self.view.downgrade();
        let shown = window.use_keyed_state(key, cx, |window, cx| Shown::new(owner, window, cx));
        let shown = shown.downgrade();
        let visible = window.is_visible();
        let view = self.view.read(cx);
        let moved = view.shown.as_ref() != Some(&shown) || view.window_visible != visible;
        if moved || view.told != Some(view.sight()) {
            self.view.update(cx, |view, cx| {
                view.shown = Some(shown);
                view.window_visible = visible;
                view.tell_sight(cx);
            });
        }
    }

    /// Which of the corners of a page over `shown` its view rounds: those it shares with the
    /// island it's on, as the island said where it is when last prepainted around the page
    /// ([`Island`]).
    fn rounded(
        pane: koyo_browser_ipc::PaneId,
        shown: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut App,
    ) -> Corners<bool> {
        let key = ElementId::NamedInteger("browser-page-island".into(), pane);
        let island = window.use_keyed_state(key, cx, |_, _| Island::default());
        let island = match theme::card::prepainted() {
            Some(now) => {
                island.update(cx, |island, _| island.0 = Some(now));
                Some(now)
            }
            None => island.read(cx).0,
        };
        island.map_or_else(Corners::default, |island| theme::card::shared_corners(shown, island))
    }

    /// The native view of `pane`'s page put over `shown`, for a page that's open with no notice
    /// over it. As the element is prepainted, with its hitbox, not as it's painted: once a frame
    /// is prepainted GPUI notes where the window's native views are, and what of its own a
    /// press finds is what none of them covers. A view moved while the frame is painted
    /// is noted where it was a frame before: after a drag that moved a pane's edge fast,
    /// the last frame's move a divider's width or more, the divider lay where GPUI still
    /// took the page to be, and a press on it picked nothing up until something else had
    /// the window drawn again (`docs/native-pages.md` 6).
    ///
    /// The native view holds the page until it has left the window (`NativePage::leave`), and
    /// the page closes in the engine as the app lets go of it: a tab closed in front closed
    /// its page at once, the views gone with it ahead of the frame drawn without the tab, and
    /// the frame before showed the page's canvas where they had been, a white frame over a page
    /// dark by what it draws (recorded on the owner's screen, 2026-12-06).
    #[cfg(all(target_os = "macos", not(test)))]
    fn place_native(
        &self,
        pane: koyo_browser_ipc::PaneId,
        shown: Bounds<Pixels>,
        rounded: Corners<bool>,
        window: &mut Window,
        cx: &mut App,
    ) -> Entity<super::native::Kept> {
        let clip = window.content_mask().bounds;
        let key = ElementId::NamedInteger("browser-native-page".into(), pane);
        let view = self.view.clone();
        let kept = super::native::keep(key, window, cx, |window, cx| {
            let held = view.clone();
            let native = super::native::NativePage::new(window, pane, move |cx| {
                held.update(cx, |view, cx| view.views_in_pane(false, cx));
            })
            .inspect_err(|why| log::error!("no place for a page: {why}"))
            .ok()?;
            view.update(cx, |view, cx| view.views_in_pane(true, cx));
            Some(native)
        });
        kept.update(cx, |kept, cx| {
            if let Some(native) = kept.0.as_ref() {
                native.place(shown, clip, rounded, window, cx);
            }
        });
        kept
    }

    /// A press on the page, which `AppKit` hands the page itself: GPUI's focus follows it into
    /// the page, so Koyo's keys are the page's, and the person has the page. Heard before the
    /// page hears it, and left to it.
    fn listen(&self, bounds: Bounds<Pixels>, window: &mut Window) {
        let down = self.view.downgrade();
        window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
            if phase == DispatchPhase::Capture && bounds.contains(&event.position) {
                let _ = down.update(cx, |view, cx| view.pressed_at(event, window, cx));
            }
        });
    }
}

/// Fills what's behind the page's view over `bounds` in `colour`: a device pixel inside the view
/// all round, the corners the view rounds (`rounded`) as round as the view's less that pixel.
/// The view's edge is antialiased where it curves, and so is a fill's that ends there, so a
/// fill that ended under that edge showed through it: a lighter line round the corner of a dark
/// page whose canvas is white, inside its island's hairline, on the owner's screen (2026-12-06).
fn paint_behind(bounds: Bounds<Pixels>, colour: Hsla, rounded: Corners<bool>, window: &mut Window) {
    let pixel = px(1.) / window.scale_factor();
    let radius = px(theme::card::INSIDE_RADIUS) - pixel;
    let radii = rounded.map(|&round| if round { radius } else { px(0.) });
    window.paint_quad(fill(bounds.inset(pixel), colour).corner_radii(radii));
}

impl BrowserView {
    /// How round the page's view is at each corner: as round as the inside of its island at
    /// those it shares with it (`PageSurface::rounded`), square at the rest.
    pub(super) fn corner_radii(&self) -> Corners<Pixels> {
        self.rounded.map(|&round| if round { px(theme::card::INSIDE_RADIUS) } else { px(0.) })
    }

    /// The colour behind the page's view, which shows wherever the view doesn't: its canvas's,
    /// once the page has said it; none, the island's card, for the inspector and while the
    /// page is coming back (`stand_in.rs`). Asked as the page is painted, not as its view is
    /// built: a page comes back as it's prepainted (`PageSurface::note_shown`), after its
    /// view was built, and the frame built before showed a white canvas behind a page with no
    /// picture, its view still to fade in: a pane all but white for a frame or two, twice in
    /// 85 tabs opened and closed, recorded on the owner's screen (2026-12-06).
    fn canvas_behind(&self) -> Option<Hsla> {
        self.canvas.filter(|_| !self.is_inspector() && !self.coming_back())
    }

    /// The page itself under its notices, taking the edits bound to it. In responsive mode
    /// it shows on the sunken area round it, with the size by the pointer while a grip is in
    /// hand.
    pub(super) fn page_element(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let p = theme::palette(cx);
        let status = self.status(cx);
        let start = self.is_start_page();
        let responsive = self.responsive.mode.is_some();
        let overlay = toolbar::overlay(self, &status, cx);
        let watched = toolbar::watched(self);
        let bar = toolbar::control_bar(self, cx);
        let marks = pointer::overlay(self, window, cx);
        let page = div()
            .id(ElementId::NamedInteger("browser-page".into(), self.pane))
            .key_context(self.key_context())
            .track_focus(&self.focus)
            .size_full()
            .relative()
            .overflow_hidden()
            .bg(if responsive { p.sunken } else { p.card })
            .child(PageSurface {
                view: cx.entity(),
                covered: overlay.is_some(),
                palette: p,
            })
            .when(start, |page| page.child(toolbar::start_page(p)))
            .children(marks)
            .children(watched)
            .children(bar)
            .children(overlay)
            .children(self.responsive.mode.as_ref().and_then(|mode| {
                grips::label(self.responsive.drag.as_ref(), mode.width, mode.height, p)
            }));
        input::edits(page, cx)
    }
}

#[cfg(test)]
mod tests;
