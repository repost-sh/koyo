// Modified by Longbridge for gpui-fast.
use super::{
    LayerScene, MacComposition, MacGpuiSurface, add_layer, begin_frame, draw_layer,
    draws_in_transaction, end_frame, hold_frames, link_anew, mount_in_order, release_frames,
    set_presents_with_transaction, surface_renderer, whole_scene_layer,
};
use crate::{TestFetches, TestTick, TestTickState, ViewFrames, next_drawable, test_renderer};
use std::{ptr::NonNull, rc::Rc};
use gpui::{
    AppContext as _, Bounds, ComposedSceneLayer, CompositionSurfaceId, ContentMask, Context,
    DevicePixels, IntoElement, ParentElement as _, PlatformHeadlessRenderer as _, Quad, Render,
    ScaledPixels, Scene, Styled as _, TestAppContext, Window, div, point, px, size,
};

use crate::metal_renderer::MetalHeadlessRenderer;
use crate::renderer::MetalRenderer;
use objc2::{rc::Weak, runtime::ProtocolObject};
use objc2_quartz_core::CAMetalDrawable;

#[gpui::test]
fn whole_scene_with_empty_layers_matches_balanced_replay(cx: &mut TestAppContext) {
    struct View;
    impl Render for View {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().size(px(64.)).bg(gpui::white()).child(
                div()
                    .size(px(64.))
                    .rounded(px(24.))
                    .overflow_hidden()
                    .child(div().size(px(64.)).bg(gpui::black())),
            )
        }
    }

    let window = cx.update(|cx| {
        cx.open_window(Default::default(), |_, cx| cx.new(|_| View))
            .unwrap()
    });
    let mut renderer = MetalHeadlessRenderer::new().unwrap();
    window
        .update(cx, |_, window, cx| {
            window.draw(cx).clear(cx);
            let scene = window.painted_scene();
            assert!(
                !scene.layers.frames.is_empty(),
                "rounded clips were compiled"
            );
            let full = ComposedSceneLayer {
                surface: CompositionSurfaceId::default(),
                ranges: vec![0..scene.len()],
            };
            let empty = ComposedSceneLayer {
                surface: CompositionSurfaceId::default(),
                ranges: vec![],
            };

            // The existing layer_scene path replays the original operations,
            // including rounded clips, and finishes the new surface scene.
            let mut replayed = Scene::default();
            replayed
                .replay_balanced(full.ranges[0].clone(), scene)
                .unwrap();
            replayed.finish();

            let side = (64. * window.scale_factor()) as i32;
            let extent = size(DevicePixels(side), DevicePixels(side));
            let expected = renderer.render_scene_to_image(&replayed, extent).unwrap();
            for (layers, expected_target) in [
                (vec![full.clone(), empty.clone()], 0),
                (vec![empty.clone(), full.clone()], 1),
                (vec![full.clone()], 0),
                (vec![empty.clone(), full, empty], 1),
            ] {
                let (target_index, borrowed) = whole_scene_layer(scene, &layers).unwrap();
                assert_eq!(target_index, expected_target);
                assert!(std::ptr::eq(borrowed, scene));
                let actual = renderer.render_scene_to_image(borrowed, extent).unwrap();
                assert_eq!(actual.as_raw(), expected.as_raw());
                assert_eq!(actual.get_pixel(1, 1).0, [255, 255, 255, 255]);
                assert_eq!(
                    actual.get_pixel(side as u32 / 2, side as u32 / 2).0,
                    [0, 0, 0, 255]
                );
            }
        })
        .unwrap();
}

#[test]
fn partial_or_split_layers_require_replay_even_when_primitives_match() {
    let mut scene = Scene::default();
    let bounds = Bounds::new(
        point(ScaledPixels(0.), ScaledPixels(0.)),
        size(ScaledPixels(64.), ScaledPixels(64.)),
    );
    scene.push_layer(bounds);
    scene.insert_primitive(Quad {
        bounds,
        content_mask: ContentMask { bounds },
        ..Default::default()
    });
    scene.pop_layer();
    scene.finish();
    let len = scene.len();
    let layer = |ranges| ComposedSceneLayer {
        surface: CompositionSurfaceId::default(),
        ranges,
    };
    // The inner range has the same sole primitive, but must restore its layer.
    for layers in [
        vec![layer(vec![1..len - 1])],
        vec![layer(vec![0..len - 1])],
        vec![layer(vec![1..len])],
        vec![layer(vec![0..1, 1..len])],
        vec![layer(vec![0..len]), layer(vec![0..len])],
        vec![layer(vec![0..len]), layer(vec![1..len - 1])],
        vec![layer(vec![0..len]), layer(vec![0..0])],
        vec![layer(vec![])],
        vec![layer(vec![]), layer(vec![])],
        vec![layer(vec![0..len + 1])],
        vec![],
    ] {
        assert!(whole_scene_layer(&scene, &layers).is_none(), "{layers:?}");
    }

    let mut empty = Scene::default();
    empty.finish();
    assert!(whole_scene_layer(&empty, &[layer(vec![])]).is_none());
    for (layers, expected_target) in [
        (vec![layer(vec![0..0])], 0),
        (vec![layer(vec![]), layer(vec![0..0]), layer(vec![])], 1),
    ] {
        let (target_index, borrowed) = whole_scene_layer(&empty, &layers).unwrap();
        assert_eq!(target_index, expected_target);
        assert!(std::ptr::eq(borrowed, &empty));
    }
    assert!(whole_scene_layer(&empty, &[layer(vec![0..0]), layer(vec![0..0])]).is_none());
}

static LEFT_PARENT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

extern "C" fn tracked_will_move_to_superview(_: &objc2::runtime::AnyObject, _: objc2::runtime::Sel, to: *mut objc2::runtime::AnyObject) {
    if to.is_null() {
        LEFT_PARENT.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    }
}

fn tracked_view() -> *mut objc2::runtime::AnyObject {
    use objc2::{class, msg_send, runtime::{AnyClass, ClassBuilder}, sel};
    let class = AnyClass::get(c"KoyoTrackedView").unwrap_or_else(|| {
        let mut decl = ClassBuilder::new(c"KoyoTrackedView", class!(NSView)).unwrap();
        // SAFETY: the method has `viewWillMoveToSuperview:`'s signature.
        unsafe {
            decl.add_method(
                sel!(viewWillMoveToSuperview:),
                tracked_will_move_to_superview as extern "C" fn(_, _, _),
            );
        }
        decl.register()
    });
    // SAFETY: `NSView`'s initializer, on a class made from it.
    unsafe {
        let view: *mut objc2::runtime::AnyObject = msg_send![class, alloc];
        msg_send![view, initWithFrame: objc2_foundation::NSRect::ZERO]
    }
}

fn subviews(parent: *mut objc2::runtime::AnyObject) -> Vec<usize> {
    use objc2::msg_send;
    // SAFETY: a live view's subviews, an array of views.
    unsafe {
        let views: *mut objc2::runtime::AnyObject = msg_send![parent, subviews];
        let count: usize = msg_send![views, count];
        (0..count)
            .map(|index| {
                let view: *mut objc2::runtime::AnyObject = msg_send![views, objectAtIndex: index];
                view as usize
            })
            .collect()
    }
}

#[test]
fn views_put_in_a_new_order_never_leave_their_parent_and_so_never_their_window() {
    use objc2::msg_send;
    let (root, other) = (tracked_view(), tracked_view());
    let (a, b, c) = (tracked_view(), tracked_view(), tracked_view());
    let id = CompositionSurfaceId::default();
    // SAFETY: live views, made above.
    unsafe {
        for view in [other, a, b, c] {
            let _: () = msg_send![root, addSubview: view];
        }
    }
    LEFT_PARENT.store(0, std::sync::atomic::Ordering::SeqCst);

    let order = [(id, c as usize, root as usize), (id, a as usize, root as usize), (id, b as usize, root as usize)];
    // SAFETY: live views, made above.
    unsafe { mount_in_order(&order) };
    assert_eq!(subviews(root), [other, c, a, b].map(|view| view as usize));

    let moved = [(id, c as usize, root as usize), (id, a as usize, other as usize), (id, b as usize, root as usize)];
    // SAFETY: live views, made above.
    unsafe { mount_in_order(&moved) };
    assert_eq!(subviews(root), [other, c, b].map(|view| view as usize));
    assert_eq!(subviews(other), [a as usize]);

    assert_eq!(LEFT_PARENT.load(std::sync::atomic::Ordering::SeqCst), 0, "a view was taken out of its parent");
}

// Koyo: a window that composes a native view, as its display link paces it: the window's own
// renderer and one GPUI surface over the view, driven through the functions the window runs
// (`start_display_link`, `stop_display_link`, `view_tick`, `display_layer`,
// `draw_in_transaction`). The link and the fetches are the test's (`TestTick`, `TestFetches`):
// a fetch, on its fetcher's queue, comes back when the test answers it, with a drawable asked of
// the layer, which a test can do as no window shows the layer. The test's thread stands in for
// the main thread, and no main queue runs.
struct ComposedWindow {
    base: MetalRenderer,
    composition: MacComposition,
    frames: ViewFrames<TestTick, TestFetches>,
    fetches: TestFetches,
    tick: Option<Rc<TestTickState>>,
}

const SIDE: i32 = 64;

// The window's own layer, as `ViewFrames` names it.
const WINDOW: Option<CompositionSurfaceId> = None;

// The layer of the surface over the native view.
fn over() -> Option<CompositionSurfaceId> {
    Some(CompositionSurfaceId::default())
}

impl ComposedWindow {
    fn new() -> Self {
        let (base, fetches) = (test_renderer(), TestFetches::default());
        Self {
            frames: ViewFrames::with_fetches(fetches.clone(), base.layer().unwrap()),
            base,
            composition: MacComposition::new(Default::default()),
            fetches,
            tick: None,
        }
    }

    // `start_display_link`, the window `visible` or not: its link made anew, or stopped, and
    // every layer's fetcher with it.
    fn link_anew(&mut self, visible: bool) {
        let tick = &mut self.tick;
        link_anew(&mut self.base, &mut self.composition, &self.frames, visible, || {
            let (link, seen) = TestTick::new();
            *tick = Some(seen);
            Some(link)
        });
    }

    // The window seen (`start_display_link`), and its link's first tick, at which nothing is
    // drawn and each layer is first lent a drawable, which has its first fetched.
    fn start(&mut self) {
        self.link_anew(true);
        self.tick(|_| {});
    }

    // `set_composition_order`: a GPUI surface made with the renderer `create_gpui_surface`
    // makes joins the window, and its layer gets a fetcher.
    fn join(&mut self) -> CompositionSurfaceId {
        let id = CompositionSurfaceId::default();
        let (renderer, metal_layer) = surface_renderer(
            Default::default(),
            &self.base,
            size(DevicePixels(SIDE), DevicePixels(SIDE)),
            1.,
        )
        .unwrap();
        let surface = MacGpuiSurface {
            view: NonNull::new(plain_view()).unwrap(),
            renderer,
            metal_layer,
            layer: Default::default(),
            input_regions: Default::default(),
        };
        self.composition.gpui_surfaces.insert(id, surface);
        let surface = self.composition.gpui_surfaces.get_mut(&id).unwrap();
        add_layer(Some(&self.frames), id, surface);
        id
    }

    fn surface(&self) -> &MacGpuiSurface {
        self.composition.gpui_surfaces.values().next().unwrap()
    }

    fn surface_mut(&mut self) -> &mut MacGpuiSurface {
        self.composition.gpui_surfaces.values_mut().next().unwrap()
    }

    fn renderer(&self, layer: Option<CompositionSurfaceId>) -> &MetalRenderer {
        match layer {
            None => &self.base,
            Some(_) => &self.surface().renderer,
        }
    }

    // The fetch of `layer`'s running on its fetcher's queue comes back with a drawable of the
    // layer's size now, which lands for its fetcher, if it hasn't stopped, and wakes the link.
    // Returns the drawable, which nothing holds once it has gone back to its layer.
    fn fetched(&self, layer: Option<CompositionSurfaceId>) -> Weak<ProtocolObject<dyn CAMetalDrawable>> {
        let renderer = self.renderer(layer);
        let drawable = next_drawable(renderer);
        let fetched = Weak::from_retained(&drawable);
        self.fetches
            .answer(&self.frames, renderer.layer().unwrap(), Some(drawable));
        fetched
    }

    // `view_tick`: a tick of the window's link lends each layer the drawable it has ready,
    // GPUI draws its frame, `frame`, and the tick ends.
    fn tick(&mut self, frame: impl FnOnce(&mut Self)) {
        begin_frame(&mut self.base, &mut self.composition, &self.frames);
        frame(self);
        end_frame(&mut self.base, &mut self.composition, &self.frames);
    }

    // A tick at which GPUI draws `scene` on the window's layer and `over` on the surface's
    // (`draw_composed`), the window's own layer's fetch, if one is on its way, having come back
    // by then, as one normally has.
    fn paced_frame(&mut self, scene: Option<LayerScene<'_>>, over: Option<LayerScene<'_>>) {
        if self.frames.fetching(WINDOW) {
            self.fetched(WINDOW);
        }
        self.tick(|window| window.draw(scene, over));
    }

    fn draw(&mut self, scene: Option<LayerScene<'_>>, over: Option<LayerScene<'_>>) {
        if let Some(scene) = scene {
            draw_layer(&mut self.base, &mut self.composition.base_layer, scene);
        }
        if let Some(over) = over {
            let surface = self.surface_mut();
            draw_layer(&mut surface.renderer, &mut surface.layer, over);
        }
    }

    // `display_layer`: `AppKit` asks the window to draw, while a person resizes it or not; a
    // frame drawn at once comes of it only when the window says so (`draw_in_transaction`).
    fn appkit_asks(&self, live_resize: bool) -> bool {
        draws_in_transaction(Some(&self.frames), live_resize)
    }

    // `draw_in_transaction`: a frame drawn at once, in Core Animation's transaction, as a live
    // resize has it and the app (`FrameAtOnce::draw`).
    fn frame_at_once(&mut self, scene: LayerScene<'_>, over: LayerScene<'_>, during: impl FnOnce(&mut Self)) {
        self.begin_at_once();
        self.draw(Some(scene), Some(over));
        during(self);
        self.end_at_once();
    }

    // The window's link is held and every fetcher stops before a frame drawn at once is drawn,
    // and the layers present in the transaction.
    fn begin_at_once(&mut self) {
        hold_frames(&mut self.base, &mut self.composition, &self.frames);
        set_presents_with_transaction(&mut self.base, &mut self.composition, true);
    }

    // The frame drawn at once is drawn, and the window's link released.
    fn end_at_once(&mut self) {
        set_presents_with_transaction(&mut self.base, &mut self.composition, false);
        release_frames(&mut self.base, &mut self.composition, &self.frames);
    }

    fn resize(&mut self, side: i32) {
        let drawable_size = size(DevicePixels(side), DevicePixels(side));
        self.base.update_drawable_size(drawable_size);
        self.surface_mut().renderer.update_drawable_size(drawable_size);
    }

    fn tick_state(&self) -> Rc<TestTickState> {
        self.tick.clone().unwrap()
    }

    fn tick_paused(&self) -> bool {
        let tick = self.tick_state();
        assert!(tick.is_live(), "the window holds its link");
        tick.is_paused()
    }

    // What the window's own layer shows: the side of the drawable last drawn for it.
    fn window_shows(&self) -> Option<i32> {
        self.composition.base_layer.shown.as_ref().map(|shown| shown.size.width.0)
    }

    // What the surface's layer shows: the side of the drawable last drawn for it.
    fn surface_shows(&self) -> Option<i32> {
        self.surface().layer.shown.as_ref().map(|shown| shown.size.width.0)
    }

    // Whether the surface's layer has a fetch on its way, which it has only with no drawable
    // ready.
    fn surface_fetching(&self) -> bool {
        self.frames.fetching(over())
    }
}

fn plain_view() -> *mut objc2::runtime::AnyObject {
    use objc2::{class, msg_send};
    // SAFETY: `NSView`'s initializer.
    unsafe {
        let view: *mut objc2::runtime::AnyObject = msg_send![class!(NSView), alloc];
        msg_send![view, initWithFrame: objc2_foundation::NSRect::ZERO]
    }
}

fn square(side: f32) -> LayerScene<'static> {
    let mut scene = Scene::default();
    let bounds = Bounds::new(
        point(ScaledPixels(0.), ScaledPixels(0.)),
        size(ScaledPixels(side), ScaledPixels(side)),
    );
    scene.insert_primitive(Quad {
        bounds,
        content_mask: ContentMask { bounds },
        ..Default::default()
    });
    scene.finish();
    LayerScene::Replayed(scene)
}

// Koyo: no paced frame asks a layer over a page for a drawable, which waits on the main thread
// while Core Animation holds the layer's: its own fetcher fetches them off the main thread, from
// the first tick that lends it one, and the layer draws only into the one it's lent.
#[test]
fn a_layer_joining_the_window_fetches_its_drawables_and_draws_only_into_what_it_is_lent() {
    let mut window = ComposedWindow::new();
    window.start();
    window.paced_frame(None, None);
    assert!(window.tick_paused(), "an idle window rests");

    window.join();
    assert!(!window.surface_fetching(), "a layer joining the window fetches nothing yet");
    assert!(window.tick_paused(), "and the window rests on");
    window.frames.wake();
    window.paced_frame(None, Some(square(16.)));
    assert_eq!(window.surface_shows(), None, "the layer, with no drawable yet, asked for none");
    assert!(window.surface_fetching(), "the tick had it fetch its first");
    assert!(window.tick_paused(), "and the link rests while it's on its way");

    window.fetched(over());
    assert!(!window.tick_paused(), "and wakes as it lands");
    window.paced_frame(None, None);
    assert_eq!(window.surface_shows(), Some(SIDE), "its drawable fetched shows the scene at the tick");
    window.fetched(over());
    window.paced_frame(None, None);
    assert!(window.tick_paused(), "and with nothing waiting, the window rests");
    assert!(
        !window.surface_fetching(),
        "the drawable nothing was drawn into is ready again, and no more is fetched"
    );
}

// Koyo: a layer whose window's link doesn't run, as while it can't be seen, asks for its
// drawables itself; it never waits for a drawable no fetcher lends, which would keep the
// window's link running for good.
#[test]
fn a_layer_of_a_window_with_no_link_draws_into_a_drawable_it_asks_for() {
    let mut window = ComposedWindow::new();
    window.join();
    assert!(!window.surface_fetching(), "a window with no link fetches nothing");
    window.draw(None, Some(square(16.)));
    assert_eq!(window.surface_shows(), Some(SIDE), "the layer draws at once");
    assert!(window.surface().layer.wanted.is_none(), "and waits for nothing");

    window.start();
    assert!(window.surface_fetching(), "the layer fetches its first drawable as the link ticks");
    window.paced_frame(None, Some(square(32.)));
    assert!(window.surface().layer.wanted.is_some(), "and now waits for the drawable it fetches");
}

// Koyo: macOS may find a window's display again while the window isn't seen, as the display
// sleeps or comes back, and a link made before stays bound to the display it had and never
// ticks: as `AppKit` says the window is seen again (`window_did_change_occlusion_state`) or on
// another screen (`window_did_change_screen`), `start_display_link` has it tick from a link made
// anew, and its layers fetch anew, what they fetched before let go of. While it isn't seen, it
// has no link.
#[test]
fn a_window_seen_again_or_on_another_screen_ticks_from_a_new_link_and_fetches_anew() {
    let mut window = ComposedWindow::new();
    window.join();
    window.start();
    let first = window.tick_state();
    window.fetched(over());

    window.link_anew(false);
    assert!(
        !first.is_live() && !window.frames.is_lending(),
        "a window that isn't seen has no link, and lends no drawable"
    );
    window.link_anew(true);
    let seen_again = window.tick_state();
    assert!(
        seen_again.is_live() && !seen_again.is_paused(),
        "seen again, it ticks from a link made anew"
    );
    window.paced_frame(None, Some(square(16.)));
    assert_eq!(
        window.surface_shows(),
        None,
        "the drawable its layer had ready before the window was hidden is let go of"
    );
    window.fetched(over());
    window.paced_frame(None, None);
    assert_eq!(window.surface_shows(), Some(SIDE), "and one its layer fetches anew is drawn into");

    window.link_anew(true);
    assert!(
        !seen_again.is_live() && window.tick_state().is_live(),
        "a window on another screen, seen all along, ticks from a link made anew too"
    );
}

// Koyo: a frame drawn at once asks Core Animation for each layer's drawable on the main thread
// (`draw_in_transaction`), which waits there until Core Animation has one to hand out, and no
// drawable the window's fetcher fetched is one it waits on: each goes back to its layer without
// the main thread, which no main queue runs here to stand in for. One that landed, its wake
// still on its way to the main thread, goes back as the fetcher stops; one on its way then goes
// back as it lands, on the fetcher's queue.
#[test]
fn a_frame_drawn_at_once_waits_on_no_drawable_the_window_fetched() {
    for landed_before_the_frame in [true, false] {
        let mut window = ComposedWindow::new();
        window.start();
        let landed = if landed_before_the_frame {
            Some(window.fetched(WINDOW))
        } else {
            window.fetches.under_way(window.base.layer().unwrap());
            None
        };

        window.begin_at_once();
        let fetched = landed.unwrap_or_else(|| window.fetched(WINDOW));
        assert!(
            fetched.load().is_none(),
            "the drawable fetched for the window, landed before the frame: \
             {landed_before_the_frame}, has gone back to its layer"
        );
        window.draw(Some(square(8.)), None);
        assert_eq!(window.window_shows(), Some(SIDE), "and the frame is drawn at once");
        window.end_at_once();
    }
}

// Koyo: a frame drawn at once presents every layer in Core Animation's transaction, as the
// page's view moves in it, with the window's link held and no fetcher lending: each layer asks
// for a drawable of its size now, never presenting one fetched before a resize, and the link
// ticks again after, the same link, as nothing changed the display it's bound to. A live resize
// has one, and so does the app (`FrameAtOnce`), which asks no question of `AppKit`.
#[test]
fn a_frame_drawn_at_once_presents_every_layer_in_the_transaction_with_the_link_held() {
    let mut window = ComposedWindow::new();
    window.join();
    window.start();
    window.fetched(over());
    window.resize(SIDE / 2);
    assert!(window.appkit_asks(true), "a live resize is drawn at once");
    let tick = window.tick_state();

    window.frame_at_once(square(8.), square(16.), |window| {
        assert!(
            tick.is_live() && tick.is_paused() && !window.frames.is_lending(),
            "the link rests, and no fetcher lends"
        );
        for (renderer, layer) in [
            (&window.base, window.base.layer().unwrap()),
            (&window.surface().renderer, &*window.surface().metal_layer),
        ] {
            assert!(renderer.presents_with_transaction() && layer.presentsWithTransaction());
        }
        assert_eq!(window.window_shows(), Some(SIDE / 2), "the window's layer is drawn at its size");
        assert_eq!(window.surface_shows(), Some(SIDE / 2), "and the surface's at its own");
    });

    assert!(tick.is_live() && !tick.is_paused(), "the link ticks again after");
    for renderer in [&window.base, &window.surface().renderer] {
        assert!(renderer.drawables_lent() && !renderer.presents_with_transaction());
    }
}

// Koyo: `AppKit` asking the window to draw with no person resizing it, as when macOS fits the
// window to a display that just came back, while Core Animation holds the layers' drawables,
// draws nothing then: the link isn't held, so no layer asks Core Animation for a drawable on
// the main thread, and it wakes, so a tick draws the window at its new size.
#[test]
fn appkit_asking_outside_a_live_resize_wakes_the_link_and_draws_at_a_tick() {
    let mut window = ComposedWindow::new();
    window.join();
    window.start();
    window.fetched(over());
    window.paced_frame(None, None);
    assert!(window.tick_paused(), "an idle window's link pauses");
    window.resize(SIDE / 2);

    assert!(!window.appkit_asks(false), "nothing is drawn at once");
    assert!(!window.tick_paused(), "the link wakes, and isn't held");
    for renderer in [&window.base, &window.surface().renderer] {
        assert!(renderer.drawables_lent() && !renderer.presents_with_transaction());
    }
    assert!(
        window.window_shows().is_none() && window.surface_shows().is_none(),
        "and no layer was drawn"
    );

    window.paced_frame(Some(square(8.)), Some(square(16.)));
    window.fetched(over());
    window.paced_frame(None, None);
    assert_eq!(
        (window.window_shows(), window.surface_shows()),
        (Some(SIDE / 2), Some(SIDE / 2)),
        "a tick draws each layer at its new size into a drawable of that size"
    );
}

// Koyo: a drawable a fetcher has ready from before a resize is the old size: it's let go of at
// the tick and the next fetched, rather than drawn into stretched. One lent at the tick, as the
// window is resized in the frame, shows the scene stretched, and the scene is drawn again into
// the next.
#[test]
fn a_ready_drawable_of_the_wrong_size_is_let_go_and_the_layer_drawn_into_its_next() {
    let mut window = ComposedWindow::new();
    window.join();
    window.start();
    window.fetched(over());
    window.resize(SIDE / 2);
    let presented = window.surface().renderer.presented();
    window.paced_frame(None, Some(square(16.)));
    assert_eq!(
        (window.surface().renderer.presented(), window.surface_shows()),
        (presented, None),
        "the drawable from before the resize isn't drawn into"
    );
    assert!(window.surface_fetching(), "it's let go of, and the next fetched");

    window.fetched(over());
    window.paced_frame(None, None);
    assert_eq!(window.surface_shows(), Some(SIDE / 2));

    window.fetched(over());
    window.tick(|window| {
        window.resize(SIDE / 4);
        window.draw(None, Some(square(8.)));
    });
    assert_eq!(window.surface_shows(), None, "drawn at the size before, the layer still wants it");
    window.fetched(over());
    window.paced_frame(None, None);
    assert_eq!(window.surface_shows(), Some(SIDE / 4));
}

#[test]
fn a_layer_without_a_drawable_shows_the_latest_scene_at_its_next_drawable() {
    let mut window = ComposedWindow::new();
    window.start();
    window.join();
    window.paced_frame(None, Some(square(16.)));
    window.paced_frame(None, Some(square(32.)));

    window.fetched(over());
    window.paced_frame(None, None);
    assert!(window.surface_fetching(), "the layer's next drawable shows what it waited to");

    window.fetched(over());
    window.paced_frame(None, Some(square(32.)));
    assert!(!window.surface_fetching(), "the layer shows the latest scene, not drawn again");

    window.paced_frame(None, Some(square(16.)));
    assert!(window.surface_fetching(), "the earlier scene is not what the layer shows");
}

// Koyo: one layer with no drawable doesn't hold up the frame, as one Core Animation kept the
// drawables of held up every frame upstream, waiting in `nextDrawable` on the main thread.
#[test]
fn a_layer_without_a_drawable_is_left_out_of_the_frame_and_the_window_drawn() {
    let mut window = ComposedWindow::new();
    window.start();
    window.join();
    window.paced_frame(Some(square(8.)), Some(square(16.)));
    assert_eq!(window.window_shows(), Some(SIDE), "the window's layer, which has its drawable, is drawn");
    assert_eq!(window.surface_shows(), None);

    window.fetched(over());
    window.paced_frame(None, None);
    assert_eq!(window.surface_shows(), Some(SIDE), "the other at the tick after its own comes");
}
