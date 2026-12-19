//! Liquid Glass `AppKit` draws (macOS 26) in GPUI's window, where the page lays it out: a circle
//! or a capsule of glass, an `NSGlassEffectView` in a native surface of its own (`surface.rs`),
//! stacked over the page and under GPUI's overlays, where what GPUI draws on it goes
//! (`shell/glass.rs`). On it, side by side, `AppKit`'s own buttons, borderless: each a symbol
//! `AppKit` draws (`crate::symbol`), greyed out as it greys out a button that's off, or nothing,
//! where GPUI draws what's on it; heard as they're pressed or clicked, and handed to what each
//! does with where it's laid out. Glass that holds a button answers the pointer as `AppKit`'s
//! glass does where the system has that (`effectIsInteractive`, macOS 27). Glass with no button
//! is under what GPUI draws and hears itself, as the spaces' marks.
//!
//! Before macOS 26 the system has no Liquid Glass, and a test's window can't host a native view:
//! there's no glass then, and GPUI draws and hears what's on it.

use std::rc::Rc;
use std::sync::Once;

use futures::StreamExt as _;
use futures::channel::mpsc::{self, UnboundedReceiver};
use futures::stream::select_all;
use gpui_kit::{App, Bounds, Context, ElementId, Entity, Pixels, SharedString, Task, Window};
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, NSObjectProtocol as _};
use objc2::{MainThreadMarker, msg_send, sel};
use objc2_app_kit::{NSButton, NSCellImagePosition, NSEventMask, NSGlassEffectView, NSView};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};

use super::surface::Surface;
use super::target::Target;
use crate::symbol::{self, Spec};

/// What a button on glass does as it's pressed or clicked, with where it's laid out: a menu
/// opens under it, a panel over it.
pub type Acted = Rc<dyn Fn(Bounds<Pixels>, &mut Window, &mut App)>;

/// A button on glass: the symbol `AppKit` draws on it, or none where GPUI draws what's on it; the
/// words its tooltip says; whether it's on, greyed out by `AppKit` while it's not; whether it acts
/// as it's pressed, as one that opens a menu does, or as it's clicked; and what it does.
#[derive(Clone)]
pub struct Button {
    pub symbol: Option<Spec>,
    pub tip: SharedString,
    pub enabled: bool,
    pub on_press: bool,
    pub acted: Acted,
}

/// What a button was last told to show, so `AppKit` is told only what changes.
#[derive(Clone, PartialEq)]
struct Shown {
    symbol: Option<Spec>,
    tip: SharedString,
    enabled: bool,
    on_press: bool,
}

/// A shape of glass, kept for as long as the page shows it: the glass and its buttons, what each
/// part does and where each was laid out.
pub struct Glass {
    native: Option<Native>,
    /// What each part does, a button's, or none for one GPUI hears itself.
    acts: Vec<Option<Acted>>,
    /// Where each part was last laid out.
    parts: Vec<Bounds<Pixels>>,
    _acts: Task<()>,
}

/// The glass in its surface, the view its buttons are in, and the buttons, each sending its
/// action to a target of its own.
struct Native {
    surface: Surface,
    glass: Retained<NSGlassEffectView>,
    content: Retained<NSView>,
    buttons: Vec<Option<Placed>>,
    /// How big the glass was last laid out, and how strongly it was shown.
    size: Option<NSSize>,
    faded: Option<f64>,
}

/// A button on the glass, what it was last told to show and where it was put.
struct Placed {
    button: Retained<NSButton>,
    target: Retained<Target>,
    shown: Option<Shown>,
    frame: Option<NSRect>,
}

/// The glass `id` names, with `buttons` on it, a part each, none where GPUI hears the part: none
/// where there's no glass, and GPUI draws and hears all of it.
pub fn glass(
    id: impl Into<ElementId>,
    buttons: Vec<Option<Button>>,
    window: &mut Window,
    cx: &mut App,
) -> Option<Entity<Glass>> {
    let glass = window.use_keyed_state(id.into(), cx, Glass::new);
    let hosted = glass.update(cx, |glass, cx| {
        glass.native.as_ref()?;
        glass.tell(buttons, window, cx);
        Some(())
    });
    hosted.map(|()| glass)
}

impl Glass {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let native = match Native::new(window) {
            Ok(native) => Some(native),
            Err(why) => {
                static SAID: Once = Once::new();
                SAID.call_once(|| log::warn!("GPUI draws what's on glass, with none: {why}"));
                None
            }
        };
        cx.on_release(|glass: &mut Self, cx| {
            if let Some(native) = glass.native.take() {
                native.remove(cx);
            }
        })
        .detach();
        Glass {
            native,
            acts: Vec::new(),
            parts: Vec::new(),
            _acts: Task::ready(()),
        }
    }

    /// Has the glass hold `buttons`: made anew where which parts have one changed, and told what
    /// to show where it did.
    fn tell(&mut self, buttons: Vec<Option<Button>>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(native) = &mut self.native else {
            return;
        };
        let held: Vec<bool> = buttons.iter().map(Option::is_some).collect();
        if native.held() != held
            && let Some(main) = MainThreadMarker::new()
        {
            let told = native.make_buttons(&held, main);
            self._acts = listen(told, window, cx);
        }
        for (placed, button) in native.buttons.iter_mut().zip(&buttons) {
            if let (Some(placed), Some(button)) = (placed, button) {
                placed.show(button);
            }
        }
        self.acts = (buttons.into_iter())
            .map(|button| button.map(|button| button.acted))
            .collect();
    }

    /// Puts the glass over `bounds`, shown as far as `clip` shows it and as strongly as `faded`
    /// says, and its buttons over `parts`, where the page laid each out.
    pub fn place(
        &mut self,
        bounds: Bounds<Pixels>,
        clip: Bounds<Pixels>,
        parts: Vec<Bounds<Pixels>>,
        faded: f32,
        window: &Window,
    ) {
        if let Some(native) = &mut self.native {
            native.place(bounds, clip, &parts, faded, window);
        }
        self.parts = parts;
    }

    /// Does what the part at `at` does, a button's that was pressed or clicked.
    fn act(&self, at: usize, window: &mut Window, cx: &mut App) {
        let (Some(Some(acted)), Some(&bounds)) = (self.acts.get(at), self.parts.get(at)) else {
            return;
        };
        let acted = Rc::clone(acted);
        acted(bounds, window, cx);
    }
}

impl Native {
    fn new(window: &Window) -> Result<Native, String> {
        let main = MainThreadMarker::new().ok_or("not on the main thread")?;
        if AnyClass::get(c"NSGlassEffectView").is_none() {
            return Err("this macOS has no Liquid Glass".into());
        }
        let glass = NSGlassEffectView::new(main);
        let content = NSView::new(main);
        glass.setContentView(Some(&content));
        let surface = Surface::unclipped(window, &glass)?;
        Ok(Native {
            surface,
            glass,
            content,
            buttons: Vec::new(),
            size: None,
            faded: None,
        })
    }

    /// Which parts hold a button.
    fn held(&self) -> Vec<bool> {
        self.buttons.iter().map(Option::is_some).collect()
    }

    /// Takes the buttons off the glass and puts on a button for each part `held` says has one,
    /// borderless, showing nothing until it's told: what each sends, by its part.
    fn make_buttons(
        &mut self,
        held: &[bool],
        main: MainThreadMarker,
    ) -> Vec<(usize, UnboundedReceiver<()>)> {
        for placed in self.buttons.drain(..).flatten() {
            placed.remove();
        }
        let mut told = Vec::new();
        for (at, &has) in held.iter().enumerate() {
            if !has {
                self.buttons.push(None);
                continue;
            }
            let button = NSButton::new(main);
            button.setBordered(false);
            button.setTitle(&NSString::new());
            button.setImagePosition(NSCellImagePosition::ImageOnly);
            let (tell, heard) = mpsc::unbounded();
            let target = Target::attach(main, &button, tell);
            self.content.addSubview(&button);
            told.push((at, heard));
            self.buttons.push(Some(Placed {
                button,
                target,
                shown: None,
                frame: None,
            }));
        }
        answer_the_pointer(&self.glass, held.contains(&true));
        told
    }

    /// Puts the glass over `bounds` within `clip`, rounded into a circle or a capsule as high as
    /// it is, as strongly as `faded`, and each button over its part.
    fn place(
        &mut self,
        bounds: Bounds<Pixels>,
        clip: Bounds<Pixels>,
        parts: &[Bounds<Pixels>],
        faded: f32,
        window: &Window,
    ) {
        self.surface.place(bounds, clip, window);
        let points = |pixels: Pixels| f64::from(f32::from(pixels));
        let size = NSSize::new(points(bounds.size.width), points(bounds.size.height));
        if self.size != Some(size) {
            self.size = Some(size);
            self.glass.setCornerRadius(size.height / 2.);
            self.content.setFrame(NSRect::new(NSPoint::new(0., 0.), size));
        }
        let faded = f64::from(faded.clamp(0., 1.));
        if self.faded != Some(faded) {
            self.faded = Some(faded);
            self.glass.setAlphaValue(faded);
        }
        for (placed, part) in self.buttons.iter_mut().zip(parts) {
            let Some(placed) = placed else {
                continue;
            };
            let (x, top) = (points(part.left() - bounds.left()), points(part.top() - bounds.top()));
            let (width, height) = (points(part.size.width), points(part.size.height));
            let frame = NSRect::new(
                NSPoint::new(x, size.height - top - height),
                NSSize::new(width, height),
            );
            if placed.frame != Some(frame) {
                placed.frame = Some(frame);
                placed.button.setFrame(frame);
            }
        }
    }

    /// Takes the glass out of the window, its buttons first sending to their targets no more.
    fn remove(self, cx: &mut App) {
        for placed in self.buttons.into_iter().flatten() {
            placed.remove();
        }
        self.surface.remove(cx);
    }
}

impl Placed {
    /// Has the button show what `button` says, telling `AppKit` only what changed.
    fn show(&mut self, button: &Button) {
        let shown = Shown {
            symbol: button.symbol,
            tip: button.tip.clone(),
            enabled: button.enabled,
            on_press: button.on_press,
        };
        if self.shown.as_ref() == Some(&shown) {
            return;
        }
        let image = shown.symbol.and_then(symbol::image);
        self.button.setImage(image.as_deref());
        self.button.setToolTip(Some(&NSString::from_str(&shown.tip)));
        self.button.setEnabled(shown.enabled);
        let sends = if shown.on_press {
            NSEventMask::LeftMouseDown
        } else {
            NSEventMask::LeftMouseUp
        };
        self.button.sendActionOn(sends);
        self.shown = Some(shown);
    }

    /// Takes the button off the glass, sending to its target no more.
    fn remove(self) {
        Target::detach(&self.button);
        self.button.removeFromSuperview();
        drop(self.target);
    }
}

/// Glass that holds a button answering the pointer as `AppKit`'s does, or not: where the system
/// has that, from macOS 27; before, the glass stays still and its buttons answer alone.
fn answer_the_pointer(glass: &NSGlassEffectView, interactive: bool) {
    if glass.respondsToSelector(sel!(setEffectIsInteractive:)) {
        // SAFETY: `effectIsInteractive` is a `BOOL` property of `NSGlassEffectView` from macOS 27
        // (`AppKit/NSGlassEffectView.h`), which this glass answers to, as just asked.
        unsafe {
            let _: () = msg_send![glass, setEffectIsInteractive: interactive];
        }
    }
}

/// Hears each button's press or click, by its part, as long as the glass holds them, and does
/// what that part does.
fn listen(
    told: Vec<(usize, UnboundedReceiver<()>)>,
    window: &mut Window,
    cx: &mut Context<Glass>,
) -> Task<()> {
    let mut heard = select_all(
        (told.into_iter()).map(|(at, heard)| heard.map(move |()| at)),
    );
    cx.spawn_in(window, async move |glass, cx| {
        while let Some(at) = heard.next().await {
            if glass.update_in(cx, |glass, window, cx| glass.act(at, window, cx)).is_err() {
                break;
            }
        }
    })
}
