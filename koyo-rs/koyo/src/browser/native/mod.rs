//! A page in Koyo's window: a Chrome-style browser whose own views are shown in the pane,
//! Chromium presenting its frames itself and `AppKit` handing it its input
//! (`docs/native-pages.md`).
//!
//! The browser host runs in Koyo's own process for it (`koyo_browser_host::embedded`): an
//! `NSView` can't be shown in another process's window. The app talks to it over a socket, as
//! it would to a process of its own. This module is the app's side of it: how the host is
//! started in the app ([`start`]), and a page's view in its pane ([`NativePage`]), a native
//! surface of GPUI's composition between the window's content and its overlays.

use std::cell::Cell;
use std::io;
use std::rc::Rc;

use gpui_kit::{AnyWindowHandle, App, AsyncApp, Bounds, ElementId, Entity, Pixels, Window};
use koyo_browser_host::embedded::Loaded;
use koyo_browser_ipc::PaneId;
use koyo_browser_ipc::client::{Connection, Embedded, Launch, Sink};
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::NSView;
use objc2_foundation::{NSPoint, NSRect, NSSize};

use crate::native::surface::Surface;

#[cfg(debug_assertions)]
pub mod probe;

/// Has a debug build say so in its log, with where from, whenever the app is forked from now
/// on. It holds the engine from here, and a fork of it can wait for good on a lock one of
/// the engine's threads held (`docs/native-pages.md` 11). The lint turns down the calls that
/// always fork (`clippy.toml`); this shows what it can't see: a program named, not given by
/// its path, with a `PATH` of its own to look in, and a fork a crate makes itself.
#[cfg(debug_assertions)]
fn say_when_forked() {
    extern "C" fn forking() {
        let from = std::backtrace::Backtrace::force_capture();
        log::error!("Koyo is being forked, which can hang with the browser engine in it:\n{from}");
    }
    static ONCE: std::sync::Once = std::sync::Once::new();
    // SAFETY: the handler logs, on the thread that forks, before the fork is made.
    ONCE.call_once(|| unsafe {
        libc::pthread_atfork(Some(forking), None, None);
    });
}

/// How the host starts in Koyo's process: as `launch` says, on the engine loaded as Koyo started.
pub struct Hosting {
    launch: Launch,
    engine: Loaded,
}

/// How to start the host in Koyo's process, or why it can't be: no engine was loaded as Koyo
/// started (`engine::load`), or Koyo has nowhere to keep profiles.
pub fn launch(cx: &App) -> Result<Hosting, String> {
    let engine = super::engine::loaded(cx)?;
    let profiles =
        super::engine::profiles().ok_or("There is no data folder to keep browsing profiles in.")?;
    let launch = Launch {
        executable: engine.host(),
        profiles,
        passkeys: super::passkeys::entitled(),
    };
    Ok(Hosting { launch, engine })
}

/// Starts the browser host in Koyo's own process, as `hosting` says, and completes the handshake;
/// from then on events go to `sink`. The handshake waits for the host, which starts on the main
/// thread: call this off it.
pub fn start(hosting: &Hosting, sink: impl Sink) -> io::Result<Connection> {
    #[cfg(debug_assertions)]
    say_when_forked();
    let Hosting { launch, engine } = hosting;
    let profiles = launch.profiles.clone();
    let engine = engine.clone();
    let data_folder = super::engine::data_folder(&profiles);
    let embedded = Embedded {
        start: Box::new(move |stream, token, clock| {
            koyo_browser_host::embedded::start(koyo_browser_host::embedded::Start {
                stream,
                token,
                clock,
                profiles,
                data_folder,
                engine,
            });
        }),
        finish: Box::new(koyo_browser_host::embedded::finish),
    };
    Connection::start_embedded(launch, embedded, sink)
}

/// A page's view in its pane: a view of Koyo's in a native surface, which the page's own
/// views fill for as long as the pane draws it.
pub struct NativePage {
    pane: PaneId,
    container: Retained<NSView>,
    surface: Surface,
    /// The window it's in, whose frames it leaves by ([`Self::leave`]).
    window: AnyWindowHandle,
    /// What's told once it has left the window, and lives until then: the page, which closes
    /// no sooner (`page.rs`).
    left: Box<dyn FnOnce(&mut App)>,
    /// Where the frames put it ([`Self::place`]).
    steps: Rc<Steps>,
    /// When the size it's put at last changed.
    resized: Cell<Option<std::time::Instant>>,
}

/// Where a frame put a page: over `bounds`, as much as `clip` shows.
#[derive(Clone, Copy, PartialEq)]
struct Put {
    bounds: Bounds<Pixels>,
    clip: Bounds<Pixels>,
}

impl Put {
    /// What covers both this and `other`.
    fn with(self, other: Put) -> Put {
        Put { bounds: self.bounds.union(&other.bounds), clip: self.clip.union(&other.clip) }
    }
}

/// Where the frames put a page: the newest one, and the last one on screen.
#[derive(Default)]
struct Steps {
    /// How many times a frame has put the page somewhere new.
    moves: Cell<u64>,
    /// Where the newest frame put it.
    drawn: Cell<Option<Put>>,
    /// Where the last frame known to be on screen put it, and which of the moves that was.
    shown: Cell<Option<(u64, Put)>>,
}

/// How long after its size last changed a page counts as being resized: a drag's moves come
/// far closer together than this.
const RESIZING_FOR: std::time::Duration = std::time::Duration::from_millis(250);

/// A page's view an element keeps under one id for as long as it's drawn: made the frame it
/// first shows, none where it couldn't be, and taken out of the window once the frame it isn't
/// drawn in is on screen ([`NativePage::leave`]).
pub struct Kept(pub Option<NativePage>);

/// The page's view kept under `id`, made by `make` the frame it first shows.
pub fn keep(
    id: impl Into<ElementId>,
    window: &mut Window,
    cx: &mut App,
    make: impl FnOnce(&Window, &mut App) -> Option<NativePage>,
) -> Entity<Kept> {
    window.use_keyed_state(id.into(), cx, |window, cx| {
        cx.on_release(|kept: &mut Kept, cx| {
            if let Some(page) = kept.0.take() {
                page.leave(cx);
            }
        })
        .detach();
        Kept(make(window, cx))
    })
}

impl NativePage {
    /// A place for `pane`'s page in `window`; `left` is told once the page has left it.
    pub fn new(
        window: &Window,
        pane: PaneId,
        left: impl FnOnce(&mut App) + 'static,
    ) -> Result<NativePage, String> {
        let main = MainThreadMarker::new().ok_or("not on the main thread")?;
        let container = NSView::new(main);
        container.setWantsLayer(true);
        let surface = Surface::new(window, &container)?;
        Ok(NativePage {
            pane,
            container,
            surface,
            window: window.window_handle(),
            left: Box::new(left),
            steps: Rc::default(),
            resized: Cell::new(None),
        })
    }

    /// Puts the page over `bounds`, as much as `clip` shows, rounding the corners `rounded` says,
    /// and its holder over it on screen.
    ///
    /// On whole points, whatever the pane's are: a page is a whole number of points in size,
    /// as its holder, a window, and Chromium's own layout are. In a view half a point
    /// over, the layer Chromium's picture is in is rounded up each time the view is resized
    /// and never comes back down, so it ends up taller than the view by what the halves add
    /// up to, the picture's top cut off and a gap at its foot (`docs/native-pages.md` 6). A
    /// pane's edges fall between points whenever a pointer set them: on a screen of two
    /// pixels a point, a pointer is on half points. Where the page reaches the edge of what
    /// shows it, it goes out to the next whole point and `clip` trims it, so nothing behind
    /// it shows beside it.
    ///
    /// A frame that puts the page somewhere new is on screen a refresh or two after the
    /// views are there, which Core Animation moves by its next refresh
    /// (`gpui_macos::drawn_frame_shown`). So until that frame is on screen the page covers
    /// where it was as well as where it is: it grows at once, and lets go of what it no longer
    /// covers once the frame is seen, when the view that drew it is drawn again. Put at once
    /// where the frame said, a page made smaller bared the frame before for a refresh or two,
    /// which has the page's canvas there, white under a page that's dark by what it draws:
    /// half the window white for a frame as a pane with such a page was split, and a white
    /// strip as a split's ratio was set, 5 times in 98 such changes recorded on the owner's
    /// screen (2026-12-06). A frame presented in the views' own transaction, as a drag along
    /// the page has it, lands with them, and the page goes where it says.
    pub fn place(
        &self,
        bounds: Bounds<Pixels>,
        clip: Bounds<Pixels>,
        rounded: gpui_kit::Corners<bool>,
        window: &Window,
        cx: &mut App,
    ) {
        let put = Put { bounds: crate::native::surface::on_whole_points(bounds, clip), clip };
        let steps = &self.steps;
        let was = steps.drawn.replace(Some(put));
        if was.is_some_and(|was| was.bounds.size != put.bounds.size) {
            self.resized.set(Some(std::time::Instant::now()));
        }
        if was != Some(put) {
            steps.moves.set(steps.moves.get() + 1);
        }
        let held = match steps.shown.get() {
            Some((_, shown)) if !gpui_macos::frame_lands_with_views(window) => shown.with(put),
            _ => put,
        };
        if held == put {
            steps.shown.set(Some((steps.moves.get(), put)));
        } else if was != Some(put) {
            self.follow(put, window, cx);
        }
        self.cover(held, rounded, window);
    }

    /// Has the page let go of what `put`, where the frame being drawn puts it, no longer
    /// covers, once that frame is on screen: the view being drawn is drawn again then, and
    /// the page put by it ([`Self::place`]). At once where the window can't say which of its
    /// frames are on screen.
    fn follow(&self, put: Put, window: &Window, cx: &mut App) {
        let steps = Rc::downgrade(&self.steps);
        let (handle, view, step) = (self.window, window.current_view(), self.steps.moves.get());
        cx.spawn(async move |cx: &mut AsyncApp| {
            let shown = cx.update(|cx| {
                handle.update(cx, |_, window, _| gpui_macos::drawn_frame_shown(window))
            });
            if let Ok(Some(shown)) = shown {
                shown.await.ok();
            }
            cx.update(|cx| {
                let Some(steps) = steps.upgrade() else {
                    return;
                };
                if steps.shown.get().is_none_or(|(at, _)| at < step) {
                    steps.shown.set(Some((step, put)));
                    cx.notify(view);
                }
            });
        })
        .detach();
    }

    /// Puts the page's view and its holder over `put`.
    fn cover(&self, put: Put, rounded: gpui_kit::Corners<bool>, window: &Window) {
        let Put { bounds, clip } = put;
        self.surface.place(bounds, clip, window);
        self.surface.round(rounded, f64::from(crate::theme::card::INSIDE_RADIUS));
        let Some(home) = crate::native::window::gpui_view(window) else {
            return;
        };
        let Some(ns_window) = home.window() else {
            return;
        };
        let height = home.frame().size.height;
        let points = |pixels: Pixels| f64::from(f32::from(pixels));
        let (x, y) = (points(bounds.left()), points(bounds.top()));
        let (w, h) = (points(bounds.size.width), points(bounds.size.height));
        let in_window = home.convertRect_toView(
            NSRect::new(NSPoint::new(x, height - y - h), NSSize::new(w, h)),
            None,
        );
        let screen = ns_window.convertRectToScreen(in_window);
        koyo_browser_host::native::place(self.pane, &self.container, &home, screen);
    }

    /// Takes the page out of its window, no frame drawing it any more, in two steps, each once
    /// the one before is on screen; at once where the window is closing.
    ///
    /// Its views stay until the frame drawn without the page is on screen. They are Core
    /// Animation's to take out, which shows the change at the screen's next refresh; the frame
    /// GPUI drew without the page reaches the screen by itself, a refresh or two later
    /// (`gpui_macos::drawn_frame_shown`). Taken out as the app found the page gone, the views
    /// left ahead of that frame, and the frame before showed through where they had been: it
    /// was drawn for a page in front of it, and has the page's canvas there, white under a page
    /// that's dark by what it draws. A white frame came of leaving such a tab, 14 times in 131
    /// switches recorded on the owner's screen (2026-12-05). Presenting GPUI's frame in the
    /// views' own transaction (`native::window::draw_in_transaction`) left one in a hundred, the
    /// two landing a refresh apart all the same. So the views stay over what the frame draws in
    /// their place, and the engine has the page on screen that long (`BrowserView::on_screen`).
    ///
    /// Then they show nothing, still in the window (`native::withdraw`), and leave it, which
    /// is what tells the engine the page is hidden, only once a frame presented after that is
    /// on screen (`gpui_macos::next_frame_shown`): what the engine shows of a page it hides
    /// would otherwise reach the screen before the views are gone from it.
    fn leave(self, cx: &mut App) {
        let NativePage {
            pane,
            container,
            surface,
            window,
            left,
            ..
        } = self;
        let held = container.clone();
        let leave = move |cx: &mut App| {
            koyo_browser_host::native::release(pane, &container);
            surface.remove(cx);
            left(cx);
        };
        let shown = window.update(cx, |_, window, _| gpui_macos::drawn_frame_shown(window));
        let Ok(Some(shown)) = shown else {
            leave(cx);
            return;
        };
        cx.spawn(async move |cx: &mut AsyncApp| {
            shown.await.ok();
            let gone = cx.update(|cx| {
                koyo_browser_host::native::withdraw(pane, &held);
                window.update(cx, |_, window, _| gpui_macos::next_frame_shown(window))
            });
            if let Ok(Some(gone)) = gone {
                gone.await.ok();
            }
            cx.update(leave);
        })
        .detach();
    }

    /// Whether the page's size has just changed, as while an edge of its pane is dragged.
    pub fn resizing(&self) -> bool {
        self.resized.get().is_some_and(|at| at.elapsed() < RESIZING_FOR)
    }
}
