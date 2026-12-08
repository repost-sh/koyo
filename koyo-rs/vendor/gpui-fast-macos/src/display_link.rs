//! Frame pacing for macOS windows.
//!
//! Koyo: on macOS 14 and later a window is paced by its view's `CADisplayLink`
//! ([`ViewFrameSource`]), and its layers' drawables are fetched off the main
//! thread ([`ViewFrames`]). Upstream paced it by a `CAMetalDisplayLink` on its
//! layer. Earlier systems use the shared `CVDisplayLink` registry described
//! below ([`WindowFrameSource`]).
//!
//! CVDisplayLink has no safe teardown: `CVDisplayLinkStop` merely flags the
//! link's io thread to exit "soon" and returns immediately, and there is no
//! way to learn when (or whether) a final output callback has finished. Two
//! crash classes came from ignoring this:
//!
//! * releasing the link after `stop` let the still-running io thread read the
//!   freed link's internals (segfault in `CVHWTime::reset`, fixed by leaking
//!   the link in #32116);
//! * releasing the dispatch source that the output callback dereferenced via
//!   its context pointer let a straggler callback read freed memory (segfault
//!   in `dispatch_source_merge_data`, Sentry issue ZED-7XR).
//!
//! Instead of leaking one link and one source per teardown (and teardown
//! happens on every resize tick, activation, and occlusion change), we keep a
//! single immortal `CVDisplayLink` per display in a static registry and have
//! windows subscribe to it:
//!
//! * Links are created lazily and never released, so the release race cannot
//!   occur. The output callback's context is the display id (an integer, not
//!   a pointer), and the only memory the callback dereferences is the static
//!   registry, so a straggler callback after `stop` is a harmless no-op.
//! * Each window owns one dispatch source for the life of the window. On
//!   window close it is removed from the registry under the lock (making it
//!   unreachable from the callback), cancelled, and genuinely released.
//! * A display's link runs iff it has subscribers; windows never start or
//!   stop links directly, so interleaved starts/stops of windows sharing a
//!   display cannot conflict.
//!
//! One tradeoff of immortal entries: a link created for a given
//! `CGDirectDisplayID` is reused forever, including after the display is
//! unplugged and one reappears with the same id, or after mode/refresh-rate
//! changes. `CVDisplayLink` looks up display timing dynamically, so a cached
//! link keeps pacing correctly; if that ever proves untrue the fix is to
//! also refresh entries from a display-reconfiguration callback, not to
//! release links (which would reintroduce the teardown race).
//!
//! Lock ordering: the output callback runs on the link's io thread and takes
//! the registry lock, possibly while holding CVDisplayLink-internal locks. To
//! avoid a lock cycle through those (undocumented) internals, we never call a
//! CoreVideo function while holding the registry lock. Registry mutations and
//! link start/stop happen on the main thread only, which keeps the `running`
//! flag and the link's actual state consistent without holding the lock
//! across the calls.
//!
//! `std::sync::Mutex` rather than `parking_lot` is deliberate: on macOS it is
//! currently backed by `os_unfair_lock`, whose priority donation resolves
//! inversions between the high-priority io thread and the main thread. (That
//! is a std implementation detail, not a guarantee; if it changes, the cost
//! is added latency under contention, not incorrectness.)

use crate::main_thread_marker;
use anyhow::Result;
use collections::FxHashMap;
use core_graphics::display::CGDirectDisplayID;
use dispatch2::{
    _dispatch_source_type_data_add, DispatchObject, DispatchQoS, DispatchQueue, DispatchQueueAttr,
    DispatchRetained, DispatchSource,
};
use gpui::{CompositionSurfaceId, DevicePixels, FrameRequestSource, PlatformFrameSignal, Size};
use gpui_util::ResultExt;
use objc2::{
    ClassType, DefinedClass, MainThreadMarker, MainThreadOnly, Message, define_class, msg_send,
    rc::{Retained, autoreleasepool},
    runtime::ProtocolObject,
    sel,
};
use objc2_app_kit::NSView;
use objc2_foundation::{NSObject, NSObjectProtocol, NSRunLoop, NSRunLoopCommonModes};
use objc2_quartz_core::{CACurrentMediaTime, CADisplayLink, CAMetalDrawable, CAMetalLayer};
use scheduler::Instant;
use std::{
    cell::{Cell, RefCell},
    collections::{BTreeMap, btree_map},
    ffi::c_void,
    mem,
    rc::Rc,
    sync::{Arc, Mutex, MutexGuard, PoisonError, Weak},
    time::Duration,
};

static REGISTRY: Mutex<Registry> = Mutex::new(Registry::new());

struct Registry {
    displays: BTreeMap<CGDirectDisplayID, DisplayEntry>,
    next_subscriber_id: u64,
}

impl Registry {
    const fn new() -> Self {
        Registry {
            displays: BTreeMap::new(),
            next_subscriber_id: 0,
        }
    }
}

struct DisplayEntry {
    link: sys::DisplayLink,
    running: bool,
    subscribers: Vec<DisplayLinkSubscriber>,
}

struct DisplayLinkSubscriber {
    id: SubscriberId,
    frame_requests: DispatchRetained<DispatchSource>,
    signal: Arc<PlatformFrameSignal>,
}

// SAFETY: Both fields wrapping raw pointers are refcounted handles to
// thread-safe objects that are valid on any thread: `sys::DisplayLink` to a
// CoreVideo object, and each subscriber's `DispatchRetained<DispatchSource>`
// to a GCD object (which the display's io thread really does use, calling
// `merge_data` from the output callback). All mutation of the entry itself
// is serialized by the registry lock.
unsafe impl Send for DisplayEntry {}

#[derive(Copy, Clone, PartialEq, Eq)]
struct SubscriberId(u64);

fn lock_registry() -> MutexGuard<'static, Registry> {
    // Proceeding past poison is safe here (the map's invariants hold after
    // any partial mutation), and panicking instead would abort the process
    // when this is reached from the extern "C" output callback.
    REGISTRY.lock().unwrap_or_else(PoisonError::into_inner)
}

fn debug_assert_main_thread() {
    debug_assert!(
        main_thread_marker().is_some(),
        "display link registry mutations must happen on the main thread; \
         the registry's lock ordering and state consistency depend on it"
    );
}

unsafe extern "C" fn display_link_output_callback(
    _display_link_out: *mut sys::CVDisplayLink,
    current_time: *const sys::CVTimeStamp,
    _output_time: *const sys::CVTimeStamp,
    _flags_in: i64,
    _flags_out: *mut i64,
    display_id: *mut c_void,
) -> i32 {
    let signal_at = PlatformFrameSignal::capture(|| {
        // Instant cannot be constructed from Mach ticks, so sample both clock domains.
        let current_host_time = objc2_core_video::CVGetCurrentHostTime();
        let received_at = Instant::now();
        let host_clock_frequency = objc2_core_video::CVGetHostClockFrequency();
        // SAFETY: CoreVideo owns this timestamp for the lifetime of the callback.
        let current_time = unsafe { current_time.as_ref() };
        frame_request_instant(
            current_time,
            current_host_time,
            host_clock_frequency,
            received_at,
        )
    });
    let display_id = display_id as usize as CGDirectDisplayID;
    let registry = lock_registry();
    if let Some(entry) = registry.displays.get(&display_id) {
        for subscriber in &entry.subscribers {
            if let Some(signal_at) = signal_at {
                subscriber
                    .signal
                    .record(signal_at, FrameRequestSource::NativeCallback);
            }
            subscriber.frame_requests.merge_data(1);
        }
    }
    0
}

/// Maps a CoreVideo host timestamp using a paired clock sample.
///
/// Invalid timestamps or clock conversions fall back to callback receipt time.
fn frame_request_instant(
    timestamp: Option<&sys::CVTimeStamp>,
    current_host_time: u64,
    host_clock_frequency: f64,
    received_at: Instant,
) -> Instant {
    let Some(timestamp) = timestamp.filter(|timestamp| {
        timestamp.version == 0 && timestamp.flags & sys::kCVTimeStampHostTimeValid != 0
    }) else {
        return received_at;
    };
    if !host_clock_frequency.is_finite() || host_clock_frequency <= 0.0 {
        return received_at;
    }
    current_host_time
        .checked_sub(timestamp.host_time)
        .and_then(|elapsed_ticks| {
            Duration::try_from_secs_f64(elapsed_ticks as f64 / host_clock_frequency).ok()
        })
        .and_then(|elapsed| received_at.checked_sub(elapsed))
        .unwrap_or(received_at)
}

fn subscribe(
    display_id: CGDirectDisplayID,
    frame_requests: DispatchRetained<DispatchSource>,
    signal: Arc<PlatformFrameSignal>,
) -> Result<SubscriberId> {
    debug_assert_main_thread();

    let needs_link = !lock_registry().displays.contains_key(&display_id);
    let new_link = if needs_link {
        // Created outside the registry lock; see the lock ordering note above.
        Some(unsafe {
            sys::DisplayLink::new(
                display_id,
                display_link_output_callback,
                display_id as usize as *mut c_void,
            )?
        })
    } else {
        None
    };

    let (subscriber_id, link_to_start) = {
        let mut registry = lock_registry();
        let registry = &mut *registry;
        let subscriber_id = SubscriberId(registry.next_subscriber_id);
        registry.next_subscriber_id += 1;
        let entry = match (registry.displays.entry(display_id), new_link) {
            // If an entry appeared since the check above, dropping `new_link`
            // is safe: a never-started link has no io thread, so releasing it
            // doesn't race.
            (btree_map::Entry::Occupied(entry), _) => entry.into_mut(),
            (btree_map::Entry::Vacant(vacant), Some(link)) => vacant.insert(DisplayEntry {
                link,
                running: false,
                subscribers: Vec::new(),
            }),
            (btree_map::Entry::Vacant(_), None) => {
                // Entries are never removed, so an entry observed above cannot
                // have disappeared while subscriptions stay on the main thread.
                anyhow::bail!("display link registry entry vanished for display {display_id}");
            }
        };
        entry.subscribers.push(DisplayLinkSubscriber {
            id: subscriber_id,
            frame_requests,
            signal,
        });
        let link_to_start = if entry.running {
            None
        } else {
            entry.running = true;
            // Clone the refcounted handle so the CVDisplayLinkStart call can
            // happen after the lock is released.
            Some(entry.link.clone())
        };
        (subscriber_id, link_to_start)
    };

    if let Some(mut link) = link_to_start {
        if let Err(error) = unsafe { link.start() } {
            let mut registry = lock_registry();
            if let Some(entry) = registry.displays.get_mut(&display_id) {
                entry.running = false;
                entry.subscribers.retain(|subscriber| {
                    if subscriber.id == subscriber_id {
                        subscriber.signal.take();
                        false
                    } else {
                        true
                    }
                });
            }
            return Err(error);
        }
    }

    Ok(subscriber_id)
}

fn unsubscribe(display_id: CGDirectDisplayID, subscriber_id: SubscriberId) {
    debug_assert_main_thread();

    let link_to_stop = {
        let mut registry = lock_registry();
        let Some(entry) = registry.displays.get_mut(&display_id) else {
            return;
        };
        entry
            .subscribers
            .retain(|subscriber| subscriber.id != subscriber_id);
        if entry.subscribers.is_empty() && entry.running {
            entry.running = false;
            Some(entry.link.clone())
        } else {
            None
        }
    };

    if let Some(mut link) = link_to_stop {
        // A final output callback can still fire after this returns; it finds
        // no subscribers for this display and does nothing.
        unsafe { link.stop().log_err() };
    }
}

/// Koyo: what [`ViewFrames`] asks of the link that ticks a window, so that a test, which has
/// no window's view to make a display link of, can stand a link of its own in.
pub trait FrameTick {
    fn set_paused(&self, paused: bool);
    fn is_paused(&self) -> bool;
}

/// Koyo: how [`ViewFrames`] has its layers' drawables fetched, each layer's on the queue of its
/// fetcher, off the main thread ([`DrawableFetcher`]), so that a test can stand in fetches it
/// answers itself, on the same queues.
pub trait FetchDrawables {
    type Fetch: FetchDrawable;

    /// What fetches `layer`'s drawables on its fetcher's queue, made on the main thread as the
    /// fetcher starts fetching.
    fn fetch(&self, layer: &Retained<CAMetalLayer>) -> Self::Fetch;
}

/// Koyo: what fetches a layer's drawables, one at a time, on the queue of the layer's fetcher.
pub trait FetchDrawable: Clone + Send + Sync + 'static {
    /// The layer's next drawable, once Core Animation has one to hand out, or none where the
    /// layer can make none, as at no size.
    fn next_drawable(&self) -> Option<FetchedDrawable>;

    /// A fetch is over, and it `landed` a drawable its fetcher keeps ready for the layer: the
    /// window's link wakes for it, on the main thread.
    fn finish(&self, landed: bool);
}

/// Koyo: a drawable of a layer's, fetched for it ahead of the frame drawn into it.
pub type Drawable = Retained<ProtocolObject<dyn CAMetalDrawable>>;

struct DisplayLinkTargetIvars {
    callback: Box<dyn Fn(&CADisplayLink)>,
}

define_class!(
    // SAFETY: `NSObject` has no subclassing requirements.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = DisplayLinkTargetIvars]
    struct DisplayLinkTarget;

    impl DisplayLinkTarget {
        #[unsafe(method(tick:))]
        fn tick(&self, link: &CADisplayLink) {
            // The callback may destroy its frame source, which lets go of the link and with it
            // the link's retain of its target.
            let target = self.retain();
            (target.ivars().callback)(link);
        }
    }

    unsafe impl NSObjectProtocol for DisplayLinkTarget {}
);

impl DisplayLinkTarget {
    fn new(
        main_thread: MainThreadMarker,
        callback: impl Fn(&CADisplayLink) + 'static,
    ) -> Retained<Self> {
        let this = Self::alloc(main_thread).set_ivars(DisplayLinkTargetIvars {
            callback: Box::new(callback),
        });
        // SAFETY: `NSObject`'s `init` is its designated initializer.
        unsafe { msg_send![super(this), init] }
    }
}

/// Koyo: the link that ticks a window on macOS 14 and later: the `CADisplayLink` `AppKit`
/// makes for the window's view (`-[NSView displayLinkWithTarget:selector:]`), which follows
/// the display the view is on, on the main run loop in its common modes. Upstream paced a
/// window with a `CAMetalDisplayLink` on its layer, which never followed a display macOS found
/// again: the Mac woken on a display plugged in while it slept left the window's link, and
/// every link made on its layer after it, silent, and the window took input and drew nothing
/// until it was closed. A view's link made before macOS has found the display again stays
/// bound to the display it had too, unpaused and never ticking, so it's made anew wherever
/// macOS may have found the window's display again: as the window is seen again, which it
/// isn't while its display sleeps or comes back, and as it goes to another screen
/// (`link_anew` in `src/fast/composition.rs`).
pub struct ViewFrameSource {
    link: Retained<CADisplayLink>,
    _main_thread: MainThreadMarker,
}

impl ViewFrameSource {
    /// Whether this system makes a view's display link (macOS 14+).
    pub fn is_available() -> bool {
        NSView::class().responds_to(sel!(displayLinkWithTarget:selector:))
    }

    /// Starts ticking for `view`, which is in a window, or returns `None` where a view has no
    /// display link.
    pub fn new(
        view: &NSView,
        main_thread: MainThreadMarker,
        callback: impl Fn(&CADisplayLink) + 'static,
    ) -> Option<Self> {
        if !Self::is_available() {
            return None;
        }
        let target = DisplayLinkTarget::new(main_thread, callback);
        // SAFETY: `target` is a `DisplayLinkTarget`, whose `tick:` takes the link that calls it.
        // The link holds its target until it's invalidated.
        let link = unsafe { view.displayLinkWithTarget_selector(&target, sel!(tick:)) };
        // SAFETY: the retained marker confines the source to the main thread, and the main run
        // loop outlives the source.
        unsafe { link.addToRunLoop_forMode(&NSRunLoop::mainRunLoop(), NSRunLoopCommonModes) };
        Some(Self {
            link,
            _main_thread: main_thread,
        })
    }
}

impl FrameTick for ViewFrameSource {
    /// A paused link ticks no more.
    fn set_paused(&self, paused: bool) {
        self.link.setPaused(paused);
    }

    fn is_paused(&self) -> bool {
        self.link.isPaused()
    }
}

impl Drop for ViewFrameSource {
    fn drop(&mut self) {
        self.link.invalidate();
    }
}

/// Koyo: when a tick of a window's link was due: the time its link says the frame before it
/// was shown at (`timestamp`, on Core Animation's clock), taken from `received_at` by how long
/// ago that was by `media_time`, Core Animation's clock as the tick ran. A timestamp from the
/// future or none at all falls back to `received_at`.
fn tick_instant(timestamp: f64, media_time: f64, received_at: Instant) -> Instant {
    Duration::try_from_secs_f64(media_time - timestamp)
        .ok()
        .and_then(|age| received_at.checked_sub(age))
        .unwrap_or(received_at)
}

/// Koyo: when the tick running now, whose link says `timestamp`, was due ([`tick_instant`]).
pub(crate) fn tick_signal(timestamp: f64) -> Instant {
    let (media_time, received_at) = (CACurrentMediaTime(), Instant::now());
    tick_instant(timestamp, media_time, received_at)
}

/// Koyo: fetches a window's layers' drawables from Core Animation, each layer's on its
/// fetcher's queue, off the main thread, and wakes the window's link on the main thread as one
/// lands. `-[CAMetalLayer nextDrawable]` waits until Core Animation has a drawable of the
/// layer's to hand out, about a second a drawable while the system doesn't show the layer, as
/// after the display woke or came back: upstream asked for a layer's drawables over a native
/// view on the main thread, in the frame, and the window, its input and the browser pages on
/// the same thread froze while it waited.
pub struct QueueFetches {
    /// Wakes the window's link on the main queue: a fetch that lands a drawable merges into it
    /// from its queue, and landings before the main queue gets to it wake the link once.
    landed: DispatchRetained<DispatchSource>,
}

impl QueueFetches {
    /// The fetches of the window whose frames are at `frames`, which they wake as a drawable
    /// lands.
    ///
    /// # Safety
    ///
    /// `frames` holds the fetches, on the main thread: it's live for as long as they are.
    unsafe fn waking(frames: *const ViewFrames) -> Self {
        // SAFETY: the source's context is `frames`, which its handler wakes on the main queue,
        // where they live. The source is cancelled as the fetches go, before `frames` does,
        // and it never runs its handler after.
        let landed = unsafe {
            let landed = DispatchSource::new(
                &raw const _dispatch_source_type_data_add as *mut _,
                0,
                0,
                Some(DispatchQueue::main()),
            );
            landed.set_context(frames.cast_mut().cast());
            landed.set_event_handler_f(wake_frames);
            // Resume before this source can ever be dropped: destroying a suspended dispatch
            // source is undefined behavior.
            landed.resume();
            landed
        };
        Self { landed }
    }
}

/// Koyo: wakes the window's frames a fetch landed a drawable for, on the main queue.
extern "C" fn wake_frames(frames: *mut c_void) {
    // SAFETY: the context of the source of `QueueFetches`, the frames that hold it, live while
    // it runs its handler ([`QueueFetches::waking`]).
    unsafe { &*frames.cast_const().cast::<ViewFrames>() }.wake();
}

impl Drop for QueueFetches {
    fn drop(&mut self) {
        // Cancelling first guarantees the handler never runs again: its context points at the
        // frames being dropped. A fetch that lands after merges into the source to no effect.
        self.landed.cancel();
    }
}

impl FetchDrawables for QueueFetches {
    type Fetch = QueueFetch;

    fn fetch(&self, layer: &Retained<CAMetalLayer>) -> QueueFetch {
        QueueFetch {
            layer: FetchedLayer(layer.clone()),
            landed: self.landed.clone(),
        }
    }
}

/// Koyo: what fetches a window's layer's drawables from Core Animation ([`QueueFetches`]).
#[derive(Clone)]
pub struct QueueFetch {
    layer: FetchedLayer,
    landed: DispatchRetained<DispatchSource>,
}

impl FetchDrawable for QueueFetch {
    /// Asked for in a pool of its own, so that nothing but its fetcher holds the drawable: it
    /// goes back to its layer as soon as the fetcher lets it go, not once the queue's thread
    /// drains a pool.
    fn next_drawable(&self) -> Option<FetchedDrawable> {
        autoreleasepool(|_| self.layer.0.nextDrawable().map(FetchedDrawable::new))
    }

    fn finish(&self, landed: bool) {
        if landed {
            self.landed.merge_data(1);
        }
    }
}

/// Koyo: a layer its fetcher's queue asks for drawables.
#[derive(Clone)]
struct FetchedLayer(Retained<CAMetalLayer>);

// SAFETY: the queue does nothing with the layer but ask it for its next drawable, which Core
// Animation lets any thread do (`-[CAMetalLayer nextDrawable]` is thread-safe), and a
// `Retained`'s retain and release are atomic. A fetch that outlives its fetcher lets go of the
// layer on the queue, which Core Animation allows of a layer on any thread.
unsafe impl Send for FetchedLayer {}
// SAFETY: as for `Send`: `nextDrawable` is the one message sent to the layer off the main
// thread, and it's thread-safe.
unsafe impl Sync for FetchedLayer {}

/// Koyo: a drawable fetched off the main thread, with its size, read as it was fetched: the
/// size of its layer's drawables then, which a resize since may have changed.
pub struct FetchedDrawable {
    drawable: Drawable,
    size: Size<DevicePixels>,
}

impl FetchedDrawable {
    pub(crate) fn new(drawable: Drawable) -> Self {
        let size = crate::renderer::drawable_size(&drawable);
        Self { drawable, size }
    }
}

// SAFETY: the queue that fetched the drawable lands it untouched, and only the main thread uses
// it from then on, or it's let go of on the queue, as its fetcher has gone. A drawable is tied
// to no thread: Metal presents one from whichever thread its command buffer is scheduled on
// (`presentDrawable:`) and lets go of it on its own, a `Retained`'s retain and release are
// atomic, and Core Animation takes a drawable let go of on any thread back.
unsafe impl Send for FetchedDrawable {}

/// Koyo: what a layer's fetcher shares with its queue while it fetches: what fetches the layer's
/// drawables, and where each fetch lands what it fetched. The fetcher holds it alone, and its
/// queue reaches it only through a `Weak`, so it goes as the fetcher stops fetching: a fetch
/// that ends after finds it gone and lets go of its drawable on the queue ([`run_fetch`]), and
/// one that landed goes back as the fetcher lets go of it. No drawable a fetcher fetched waits
/// on the main thread to go back to its layer, and the queue hops to the main thread only to
/// wake the window's link for a drawable that landed. A frame drawn at once stops every fetcher
/// and asks Core Animation for drawables on the main thread (`draw_in_transaction` in
/// `src/window.rs`), which wait there until one goes back: had a drawable gone to the main
/// thread through the main queue, behind that frame, with Core Animation's others on screen and
/// in the transaction, the main thread would wait for good.
struct Landing<F> {
    fetch: F,
    /// What the fetch on its way brought back, once it's back: the layer's next drawable, or
    /// none.
    back: Mutex<Option<Option<FetchedDrawable>>>,
}

impl<F> Landing<F> {
    fn back(&self) -> MutexGuard<'_, Option<Option<FetchedDrawable>>> {
        self.back.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Koyo: runs a fetch on the queue of a layer's fetcher, which `landing` is a `Weak` of what it
/// shares with the queue, made raw ([`DrawableFetcher::fetch`]). Nothing is fetched for a
/// fetcher that stopped before the fetch ran, and what's fetched for one that stopped as it ran
/// is let go of here.
extern "C" fn run_fetch<F: FetchDrawable>(landing: *mut c_void) {
    // SAFETY: the context is a `Weak<Landing<F>>` made raw for this call alone.
    let landing = unsafe { Weak::from_raw(landing.cast_const().cast::<Landing<F>>()) };
    let Some(fetch) = landing.upgrade().map(|landing| landing.fetch.clone()) else {
        return;
    };
    let fetched = fetch.next_drawable();
    let landed = match landing.upgrade() {
        Some(landing) => {
            let landed = fetched.is_some();
            *landing.back() = Some(fetched);
            landed
        }
        None => {
            drop(fetched);
            false
        }
    };
    fetch.finish(landed);
}

/// Koyo: a layer's drawable fetcher, for as long as the layer is in the window. It keeps at
/// most one drawable ready for the layer's next frame and has at most one fetch on its way,
/// never both: the first is fetched as the layer is first lent one, and the next as the ready
/// one is drawn into, so one normally waits at the next tick. Its fetches run on a serial queue
/// of its own, so a layer whose drawables Core Animation holds on to holds up no other layer's.
struct DrawableFetcher<F> {
    layer: Retained<CAMetalLayer>,
    queue: DispatchRetained<DispatchQueue>,
    /// What the fetcher shares with its queue while it fetches; none until it's first lent a
    /// drawable, and once it stops.
    landing: Option<Arc<Landing<F>>>,
    next: NextDrawable,
}

/// Koyo: where a layer's next drawable is.
enum NextDrawable {
    /// Nowhere: the fetcher hasn't fetched since it was made or stopped, and fetches as the
    /// layer is next lent a drawable; or the last fetch came back empty, as the layer can make
    /// no drawable, at no size, say, and one is fetched when the layer next wants one.
    Missing,
    Fetching,
    Ready(FetchedDrawable),
    /// Lent to the layer's renderer for the frame being drawn, at this size.
    Lent(Size<DevicePixels>),
}

// Koyo: a fetcher's queue holds a `Weak` of what it shares with the fetcher, which is `Send` as
// what fetches is and a drawable fetched is.
impl<F: FetchDrawable> DrawableFetcher<F>
where
    Weak<Landing<F>>: Send,
{
    /// Koyo: a fetcher for `layer`, which fetches nothing until the layer is first lent a
    /// drawable.
    fn new(layer: &CAMetalLayer) -> Self {
        let attributes = DispatchQueueAttr::with_qos_class(
            DispatchQueueAttr::SERIAL,
            DispatchQoS::UserInteractive,
            0,
        );
        Self {
            layer: layer.retain(),
            queue: DispatchQueue::new("gpui.drawable_fetcher", Some(&attributes)),
            landing: None,
            next: NextDrawable::Missing,
        }
    }

    /// Koyo: fetches the layer's next drawable on the fetcher's queue, unless one is ready or
    /// on its way.
    fn fetch(&mut self, fetches: &impl FetchDrawables<Fetch = F>) {
        if !matches!(self.next, NextDrawable::Missing) {
            return;
        }
        let layer = &self.layer;
        let landing = self.landing.get_or_insert_with(|| {
            Arc::new(Landing {
                fetch: fetches.fetch(layer),
                back: Mutex::new(None),
            })
        });
        let landing = Weak::into_raw(Arc::downgrade(landing));
        // SAFETY: `run_fetch::<F>` takes the `Weak<Landing<F>>` back from its context, once,
        // on the queue, which may hold it as it's `Send`.
        unsafe {
            self.queue
                .exec_async_f(landing.cast_mut().cast(), run_fetch::<F>);
        }
        self.next = NextDrawable::Fetching;
    }

    /// Koyo: stops fetching: what the fetcher has ready or landed for it goes back to the layer
    /// here, and what a fetch still on its way fetches goes back on the queue. It fetches again
    /// as the layer is next lent a drawable.
    fn stop(&mut self) {
        self.landing = None;
        self.next = NextDrawable::Missing;
    }

    /// Koyo: takes what a fetch on its way brought back, once it's back.
    fn settle(&mut self) {
        if let NextDrawable::Fetching = self.next
            && let Some(back) = self.landing.as_ref().and_then(|landing| landing.back().take())
        {
            self.next = back.map_or(NextDrawable::Missing, NextDrawable::Ready);
        }
    }

    /// Koyo: lends the drawable ready, if it's `size`, the size the layer's drawables are now;
    /// one from before a resize is let go of, and the next fetched. A fetcher that isn't
    /// fetching starts.
    fn lend(
        &mut self,
        fetches: &impl FetchDrawables<Fetch = F>,
        size: Size<DevicePixels>,
    ) -> Option<Drawable> {
        self.settle();
        match mem::replace(&mut self.next, NextDrawable::Missing) {
            NextDrawable::Ready(ready) if ready.size == size => {
                self.next = NextDrawable::Lent(size);
                return Some(ready.drawable);
            }
            NextDrawable::Ready(_) => {}
            NextDrawable::Missing if self.landing.is_none() => {}
            other => {
                self.next = other;
                return None;
            }
        }
        self.fetch(fetches);
        None
    }

    /// Koyo: takes back the drawable lent, `unused` if nothing was drawn into it, and has the
    /// next fetched once one is drawn into or the layer `wants` one. Returns whether one was
    /// drawn into.
    fn give_back(
        &mut self,
        fetches: &impl FetchDrawables<Fetch = F>,
        unused: Option<Drawable>,
        wants: bool,
    ) -> bool {
        self.settle();
        let drew = match (&self.next, unused) {
            (&NextDrawable::Lent(size), Some(drawable)) => {
                self.next = NextDrawable::Ready(FetchedDrawable { drawable, size });
                false
            }
            (NextDrawable::Lent(_), None) => {
                self.next = NextDrawable::Missing;
                true
            }
            _ => false,
        };
        if drew || wants {
            self.fetch(fetches);
        }
        drew
    }

    fn debug_state(&self) -> &'static str {
        match self.next {
            NextDrawable::Missing if self.landing.is_none() => "unfetched",
            NextDrawable::Missing => "missing",
            NextDrawable::Fetching => "fetching",
            NextDrawable::Ready(_) => "ready",
            NextDrawable::Lent(_) => "lent",
        }
    }
}

/// A window's display link and its layers' drawable fetchers, shared with
/// GPUI's frame waker so that a wake reaches the current link without taking
/// the window's lock.
///
/// The link pauses after any tick in which GPUI neither drew, presented, nor
/// asked for another frame, so an idle window fetches no more drawables. GPUI
/// decides when frames are needed (including presenting after high-rate
/// input); this only stops the link between those decisions.
///
/// Koyo: the window's view's display link ticks ([`ViewFrameSource`]), and each
/// layer of the window, its own and each over a native view, has a drawable
/// fetcher of its own for as long as it's in the window ([`DrawableFetcher`]),
/// which fetches off the main thread ([`QueueFetches`]). At a tick each layer is
/// lent the drawable its fetcher has ready ([`ViewFrames::lend`]); the main
/// thread never asks Core Animation for one, which waits until Core Animation
/// has one to hand out: a second a frame after the display woke.
pub struct ViewFrames<Tick = ViewFrameSource, Fetches: FetchDrawables = QueueFetches> {
    /// Koyo: the window's link.
    link: RefCell<Link<Tick>>,
    /// Koyo: what fetches the window's layers' drawables.
    fetches: Fetches,
    /// Koyo: the fetcher of the window's own layer.
    window: RefCell<DrawableFetcher<Fetches::Fetch>>,
    /// Koyo: the fetcher of each layer over a native view, by the layer's surface.
    layers: RefCell<FxHashMap<CompositionSurfaceId, DrawableFetcher<Fetches::Fetch>>>,
    /// Whether GPUI asked for a frame since the current tick began.
    woken: Cell<bool>,
}

/// Koyo: the link that ticks a window, if it has one.
enum Link<Tick> {
    /// None, as the window isn't seen.
    Unlinked,
    /// The link ticks the window, and its layers draw into the drawables their fetchers lend
    /// them.
    Ticking(Tick),
    /// The link rests through a frame drawn at once, whose layers ask Core Animation for their
    /// drawables ([`ViewFrames::hold`]).
    Held(Tick),
}

impl ViewFrames {
    /// Koyo: the frames of a window whose own layer is `layer`, which no link ticks yet
    /// ([`ViewFrames::link`]).
    pub fn new(layer: &CAMetalLayer) -> Rc<Self> {
        Rc::new_cyclic(|frames| {
            // SAFETY: the frames hold the fetches, which wake them through this pointer.
            let fetches = unsafe { QueueFetches::waking(frames.as_ptr()) };
            Self::with_fetches(fetches, layer)
        })
    }
}

impl<Tick: FrameTick, Fetches: FetchDrawables> ViewFrames<Tick, Fetches> {
    /// Koyo: the frames of a window whose own layer is `layer`, its layers' drawables fetched
    /// through `fetches`.
    pub(crate) fn with_fetches(fetches: Fetches, layer: &CAMetalLayer) -> Self {
        Self {
            link: RefCell::new(Link::Unlinked),
            fetches,
            window: RefCell::new(DrawableFetcher::new(layer)),
            layers: RefCell::default(),
            woken: Cell::new(false),
        }
    }

    /// Koyo: `tick` ticks the window from now on, in place of the link before, and every
    /// layer's fetcher starts anew: what they fetched before goes back to their layers. A link
    /// made while the window draws a frame at once rests until the frame is drawn.
    pub fn link(&self, tick: Tick) {
        let unlinked = {
            let mut link = self.link.borrow_mut();
            let linked = match *link {
                Link::Held(_) => {
                    tick.set_paused(true);
                    Link::Held(tick)
                }
                Link::Unlinked | Link::Ticking(_) => Link::Ticking(tick),
            };
            mem::replace(&mut *link, linked)
        };
        drop(unlinked);
        self.stop_fetching();
    }

    /// Koyo: the window's link stops, and every layer's fetcher with it.
    pub fn unlink(&self) {
        let unlinked = self.link.replace(Link::Unlinked);
        drop(unlinked);
        self.stop_fetching();
    }

    /// Koyo: the window draws a frame at once: its link rests and every layer's fetcher stops,
    /// what they fetched going back to their layers, and the layers ask Core Animation for
    /// their drawables until the window's frames are released ([`ViewFrames::release`]).
    pub fn hold(&self) {
        {
            let mut link = self.link.borrow_mut();
            *link = match mem::replace(&mut *link, Link::Unlinked) {
                Link::Ticking(tick) => {
                    tick.set_paused(true);
                    Link::Held(tick)
                }
                other => other,
            };
        }
        self.stop_fetching();
    }

    /// Koyo: the frame drawn at once is drawn: the window's link ticks again, and its layers'
    /// fetchers fetch as they're next lent a drawable.
    pub fn release(&self) {
        {
            let mut link = self.link.borrow_mut();
            *link = match mem::replace(&mut *link, Link::Unlinked) {
                Link::Held(tick) => Link::Ticking(tick),
                other => other,
            };
        }
        self.wake();
    }

    /// Koyo: whether the window's layers draw into the drawables their fetchers lend them: while
    /// its link ticks it. Otherwise each asks Core Animation for its own.
    pub fn is_lending(&self) -> bool {
        matches!(*self.link.borrow(), Link::Ticking(_))
    }

    fn stop_fetching(&self) {
        self.window.borrow_mut().stop();
        for fetcher in self.layers.borrow_mut().values_mut() {
            fetcher.stop();
        }
    }

    /// Koyo: gives the layer of `surface`, `layer`, a fetcher of its own, as it joins the
    /// window.
    pub fn add_layer(&self, surface: CompositionSurfaceId, layer: &CAMetalLayer) {
        let replaced = self
            .layers
            .borrow_mut()
            .insert(surface, DrawableFetcher::new(layer));
        drop(replaced);
    }

    /// Koyo: takes the fetcher of the layer of `surface` away, as the layer leaves the window.
    pub fn remove_layer(&self, surface: CompositionSurfaceId) {
        let removed = self.layers.borrow_mut().remove(&surface);
        drop(removed);
    }

    pub fn wake(&self) {
        self.woken.set(true);
        // A link being replaced starts unpaused, so skipping it is safe.
        if let Ok(link) = self.link.try_borrow()
            && let Link::Ticking(tick) = &*link
        {
            tick.set_paused(false);
        }
    }

    pub fn begin_frame(&self) {
        self.woken.set(false);
    }

    /// Koyo: runs `use_fetcher` with the fetcher of the layer of `surface`, the window's own for
    /// none, if the layer is in the window.
    fn with_fetcher<R>(
        &self,
        surface: Option<CompositionSurfaceId>,
        use_fetcher: impl FnOnce(&mut DrawableFetcher<Fetches::Fetch>, &Fetches) -> R,
    ) -> Option<R> {
        match surface {
            None => Some(use_fetcher(&mut self.window.borrow_mut(), &self.fetches)),
            Some(surface) => (self.layers.borrow_mut().get_mut(&surface))
                .map(|fetcher| use_fetcher(fetcher, &self.fetches)),
        }
    }

    /// Koyo: lends the layer of `surface`, the window's own for none, the drawable its fetcher
    /// has ready, for the frame the tick draws, if it's `size`, the size the layer's drawables
    /// are now: one from before a resize is let go of and the next fetched, and the layer waits
    /// for it. A fetcher first lent a drawable fetches its first.
    pub fn lend(
        &self,
        surface: Option<CompositionSurfaceId>,
        size: Size<DevicePixels>,
    ) -> Option<Drawable> {
        self.with_fetcher(surface, |fetcher, fetches| fetcher.lend(fetches, size))
            .flatten()
    }

    /// Koyo: the frame is drawn, and the layer of `surface` gives back the drawable lent it,
    /// `unused` if nothing was drawn into it, which its fetcher has ready again. The next is
    /// fetched once one is drawn into, or once the layer `wants` one and has none ready or on
    /// its way, as after a fetch came back empty. Returns whether the layer was drawn into the
    /// drawable lent it.
    pub fn give_back(
        &self,
        surface: Option<CompositionSurfaceId>,
        unused: Option<Drawable>,
        wants: bool,
    ) -> bool {
        self.with_fetcher(surface, |fetcher, fetches| {
            fetcher.give_back(fetches, unused, wants)
        })
        .unwrap_or(false)
    }

    pub fn debug_state(&self) -> serde_json::Value {
        let link = self.link.try_borrow().ok();
        let tick = link.as_deref().and_then(|link| match link {
            Link::Unlinked => None,
            Link::Ticking(tick) | Link::Held(tick) => Some(tick),
        });
        let window = self.window.try_borrow().ok();
        let layers = self.layers.try_borrow().ok();
        serde_json::json!({
            "kind": "CADisplayLink",
            "linked": tick.is_some(),
            "held": link.as_deref().map(|link| matches!(link, Link::Held(_))),
            "paused": tick.map(FrameTick::is_paused),
            // Koyo: where each layer's next drawable is, the window's own layer's first.
            "drawables": window.zip(layers).map(|(window, layers)| {
                std::iter::once(&*window)
                    .chain(layers.values())
                    .map(DrawableFetcher::debug_state)
                    .collect::<Vec<_>>()
            }),
            "woken": self.woken.get(),
        })
    }

    /// Ends a tick, pausing the link if GPUI neither drew nor asked for
    /// another frame while it ran. Returns whether it paused.
    ///
    /// Koyo: `drew` is whether any layer of the window was drawn into the drawable lent it at
    /// the tick. A layer that waits for a drawable on its way keeps the link from pausing no
    /// more than a resting window: the drawable wakes the link as it lands
    /// ([`FetchDrawable::finish`]). A paused window's fetchers keep what they have ready, and
    /// fetch nothing more.
    pub fn end_frame(&self, drew: bool) -> bool {
        let pause = !drew && !self.woken.get();
        if pause && let Link::Ticking(tick) = &*self.link.borrow() {
            tick.set_paused(true);
        }
        pause
    }

    /// Koyo: whether the layer of `surface`, the window's own for none, has a fetch on its way,
    /// which it has only with no drawable ready.
    #[cfg(test)]
    pub(crate) fn fetching(&self, surface: Option<CompositionSurfaceId>) -> bool {
        self.with_fetcher(surface, |fetcher, _| {
            fetcher.settle();
            matches!(fetcher.next, NextDrawable::Fetching)
        })
        .unwrap_or(false)
    }
}

/// Koyo: a link a test makes off the main thread. The test keeps its [`TestTickState`], which
/// says whether the link is paused and whether it's been dropped, as a display link is
/// invalidated when it is.
#[cfg(test)]
pub(crate) struct TestTick(Rc<TestTickState>);

#[cfg(test)]
#[derive(Default)]
pub(crate) struct TestTickState {
    paused: Cell<bool>,
    dropped: Cell<bool>,
}

#[cfg(test)]
impl TestTick {
    pub(crate) fn new() -> (Self, Rc<TestTickState>) {
        let state = Rc::<TestTickState>::default();
        (Self(state.clone()), state)
    }
}

#[cfg(test)]
impl TestTickState {
    pub(crate) fn is_paused(&self) -> bool {
        self.paused.get()
    }

    pub(crate) fn is_live(&self) -> bool {
        !self.dropped.get()
    }
}

#[cfg(test)]
impl Drop for TestTick {
    fn drop(&mut self) {
        self.0.dropped.set(true);
    }
}

#[cfg(test)]
impl FrameTick for TestTick {
    fn set_paused(&self, paused: bool) {
        self.0.paused.set(paused);
    }

    fn is_paused(&self) -> bool {
        self.0.paused.get()
    }
}

/// Koyo: fetches a test answers itself ([`TestFetches::answer`]), run on the fetchers' own
/// queues as every fetch is: a fetch waits on its queue for the test's answer, where Core
/// Animation's waits for a drawable to hand out. The test's thread stands in for the main
/// thread, and no main queue runs.
#[cfg(test)]
#[derive(Clone)]
pub(crate) struct TestFetches(Rc<TestFetching>);

#[cfg(test)]
struct TestFetching {
    /// What fetches each layer's drawables, by the order the fetchers started fetching in.
    fetchers: RefCell<Vec<TestFetcher>>,
    /// Which fetchers a fetch has started on the queue for, by their place in `fetchers`.
    started: (
        std::sync::mpsc::Sender<usize>,
        std::sync::mpsc::Receiver<usize>,
    ),
    /// The fetchers a fetch started for and the test hasn't answered.
    running: RefCell<Vec<usize>>,
}

/// Koyo: what fetches a layer's drawables, as the test sees it.
#[cfg(test)]
struct TestFetcher {
    layer: Retained<CAMetalLayer>,
    answer: std::sync::mpsc::Sender<Option<FetchedDrawable>>,
    finished: std::sync::mpsc::Receiver<bool>,
}

/// Koyo: what fetches a layer's drawables, as its queue runs it.
#[cfg(test)]
#[derive(Clone)]
pub(crate) struct TestFetch {
    fetcher: usize,
    started: std::sync::mpsc::Sender<usize>,
    answers: Arc<Mutex<std::sync::mpsc::Receiver<Option<FetchedDrawable>>>>,
    finished: std::sync::mpsc::Sender<bool>,
}

/// Koyo: how long a test waits for a fetch to start or finish on its queue.
#[cfg(test)]
const FETCH_PATIENCE: Duration = Duration::from_secs(10);

#[cfg(test)]
impl Default for TestFetches {
    fn default() -> Self {
        Self(Rc::new(TestFetching {
            fetchers: RefCell::default(),
            started: std::sync::mpsc::channel(),
            running: RefCell::default(),
        }))
    }
}

#[cfg(test)]
impl TestFetches {
    /// Waits for a fetch of `layer`'s to start on its fetcher's queue, unless one has, and
    /// returns its fetcher's place.
    pub(crate) fn under_way(&self, layer: &CAMetalLayer) -> usize {
        loop {
            let running = self.0.running.borrow().iter().copied().find(|&fetcher| {
                std::ptr::eq(&*self.0.fetchers.borrow()[fetcher].layer, layer)
            });
            if let Some(fetcher) = running {
                return fetcher;
            }
            let started = (self.0.started.1)
                .recv_timeout(FETCH_PATIENCE)
                .expect("a fetch of the layer's starts");
            self.0.running.borrow_mut().push(started);
        }
    }

    /// Answers the fetch of `layer`'s running on its fetcher's queue with `drawable`, as Core
    /// Animation would, and waits for it to finish; then wakes `frames` if it landed a
    /// drawable, as the main queue would.
    pub(crate) fn answer<Tick: FrameTick>(
        &self,
        frames: &ViewFrames<Tick, Self>,
        layer: &CAMetalLayer,
        drawable: Option<Drawable>,
    ) {
        let fetcher = self.under_way(layer);
        self.0.running.borrow_mut().retain(|&running| running != fetcher);
        let landed = {
            let fetchers = self.0.fetchers.borrow();
            let fetcher = &fetchers[fetcher];
            let fetched = drawable.map(|drawable| autoreleasepool(|_| FetchedDrawable::new(drawable)));
            fetcher
                .answer
                .send(fetched)
                .expect("the fetch waits for its answer");
            fetcher
                .finished
                .recv_timeout(FETCH_PATIENCE)
                .expect("the fetch finishes")
        };
        if landed {
            frames.wake();
        }
    }
}

#[cfg(test)]
impl FetchDrawables for TestFetches {
    type Fetch = TestFetch;

    fn fetch(&self, layer: &Retained<CAMetalLayer>) -> TestFetch {
        let (answer, answers) = std::sync::mpsc::channel();
        let (finish, finished) = std::sync::mpsc::channel();
        let mut fetchers = self.0.fetchers.borrow_mut();
        fetchers.push(TestFetcher {
            layer: layer.clone(),
            answer,
            finished,
        });
        TestFetch {
            fetcher: fetchers.len() - 1,
            started: self.0.started.0.clone(),
            answers: Arc::new(Mutex::new(answers)),
            finished: finish,
        }
    }
}

#[cfg(test)]
impl FetchDrawable for TestFetch {
    /// A fetch the test never answers, as it ends, comes back empty.
    fn next_drawable(&self) -> Option<FetchedDrawable> {
        self.started.send(self.fetcher).ok();
        let answers = self.answers.lock().ok()?;
        answers.recv().ok().flatten()
    }

    /// A test that no longer waits for the fetch hears nothing of it.
    fn finish(&self, landed: bool) {
        self.finished.send(landed).ok();
    }
}

/// Koyo: a renderer of a window's own layer for a test, its drawables 64 pixels square.
#[cfg(test)]
pub(crate) fn test_renderer() -> crate::renderer::MetalRenderer {
    let mut renderer = crate::renderer::MetalRenderer::new(Default::default(), false, false)
        .expect("a renderer");
    renderer.update_drawable_size(gpui::size(DevicePixels(64), DevicePixels(64)));
    renderer
}

/// Koyo: a drawable of `renderer`'s layer, which the test alone holds: Core Animation's own
/// hold on it is let go of with the pool it's asked for in.
#[cfg(test)]
pub(crate) fn next_drawable(renderer: &crate::renderer::MetalRenderer) -> Drawable {
    autoreleasepool(|_| renderer.layer().and_then(|layer| layer.nextDrawable()))
        .expect("a drawable of the layer's")
}

/// A per-window source of frame requests, paced by the display the window is
/// on. The wrapped dispatch source coalesces vsync ticks from the display's
/// io thread and invokes `callback(data)` on the main queue.
pub struct WindowFrameSource {
    frame_requests: DispatchRetained<DispatchSource>,
    registration: Option<(CGDirectDisplayID, SubscriberId)>,
    signal: Arc<PlatformFrameSignal>,
}

impl WindowFrameSource {
    pub fn new(data: *mut c_void, callback: extern "C" fn(*mut c_void)) -> Self {
        let frame_requests = unsafe {
            let frame_requests = DispatchSource::new(
                &raw const _dispatch_source_type_data_add as *mut _,
                0,
                0,
                Some(DispatchQueue::main()),
            );
            frame_requests.set_context(data);
            frame_requests.set_event_handler_f(callback);
            // Resume before this source can ever be dropped: destroying a
            // suspended dispatch source is undefined behavior (#50875).
            frame_requests.resume();
            frame_requests
        };
        Self {
            frame_requests,
            registration: None,
            signal: Arc::new(PlatformFrameSignal::new()),
        }
    }

    pub fn start(&mut self, display_id: CGDirectDisplayID) -> Result<()> {
        self.stop();
        let subscriber_id =
            subscribe(display_id, self.frame_requests.clone(), self.signal.clone())?;
        self.registration = Some((display_id, subscriber_id));
        Ok(())
    }

    pub fn debug_state(&self) -> serde_json::Value {
        serde_json::json!({
            "kind": "CVDisplayLink",
            "attached": self.registration.is_some(),
            "display_id": self.registration.map(|(display_id, _)| display_id),
        })
    }

    pub fn take_signal(&self) -> Option<(Instant, FrameRequestSource)> {
        self.signal.take()
    }

    pub fn stop(&mut self) {
        if let Some((display_id, subscriber_id)) = self.registration.take() {
            unsubscribe(display_id, subscriber_id);
        }
        self.signal.take();
    }
}

impl Drop for WindowFrameSource {
    fn drop(&mut self) {
        self.stop();
        // Unsubscribing makes this source unreachable from the output
        // callback, so unlike before (ZED-7XR) it is safe to actually release
        // it. Cancelling first guarantees the event handler never runs again;
        // its context points at the window's native view, which may be
        // deallocated after this.
        self.frame_requests.cancel();
    }
}

mod sys {
    //! Derived from display-link crate under the following license:
    //! <https://github.com/BrainiumLLC/display-link/blob/master/LICENSE-MIT>
    //! Apple docs: [CVDisplayLink](https://developer.apple.com/documentation/corevideo/cvdisplaylinkoutputcallback?language=objc)
    #![allow(dead_code, non_upper_case_globals)]

    use anyhow::Result;
    use core_graphics::display::CGDirectDisplayID;
    use foreign_types::{ForeignType, foreign_type};
    use std::{
        ffi::c_void,
        fmt::{self, Debug, Formatter},
    };

    #[derive(Debug)]
    pub enum CVDisplayLink {}

    foreign_type! {
        pub unsafe type DisplayLink {
            type CType = CVDisplayLink;
            fn drop = CVDisplayLinkRelease;
            fn clone = CVDisplayLinkRetain;
        }
    }

    impl Debug for DisplayLink {
        fn fmt(&self, formatter: &mut Formatter) -> fmt::Result {
            formatter
                .debug_tuple("DisplayLink")
                .field(&self.as_ptr())
                .finish()
        }
    }

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    pub(crate) struct CVTimeStamp {
        pub version: u32,
        pub video_time_scale: i32,
        pub video_time: i64,
        pub host_time: u64,
        pub rate_scalar: f64,
        pub video_refresh_period: i64,
        pub smpte_time: CVSMPTETime,
        pub flags: u64,
        pub reserved: u64,
    }

    pub type CVTimeStampFlags = u64;

    pub const kCVTimeStampVideoTimeValid: CVTimeStampFlags = 1 << 0;
    pub const kCVTimeStampHostTimeValid: CVTimeStampFlags = 1 << 1;
    pub const kCVTimeStampSMPTETimeValid: CVTimeStampFlags = 1 << 2;
    pub const kCVTimeStampVideoRefreshPeriodValid: CVTimeStampFlags = 1 << 3;
    pub const kCVTimeStampRateScalarValid: CVTimeStampFlags = 1 << 4;
    pub const kCVTimeStampTopField: CVTimeStampFlags = 1 << 16;
    pub const kCVTimeStampBottomField: CVTimeStampFlags = 1 << 17;
    pub const kCVTimeStampVideoHostTimeValid: CVTimeStampFlags =
        kCVTimeStampVideoTimeValid | kCVTimeStampHostTimeValid;
    pub const kCVTimeStampIsInterlaced: CVTimeStampFlags =
        kCVTimeStampTopField | kCVTimeStampBottomField;

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    pub(crate) struct CVSMPTETime {
        pub subframes: i16,
        pub subframe_divisor: i16,
        pub counter: u32,
        pub time_type: u32,
        pub flags: u32,
        pub hours: i16,
        pub minutes: i16,
        pub seconds: i16,
        pub frames: i16,
    }

    pub type CVSMPTETimeType = u32;

    pub const kCVSMPTETimeType24: CVSMPTETimeType = 0;
    pub const kCVSMPTETimeType25: CVSMPTETimeType = 1;
    pub const kCVSMPTETimeType30Drop: CVSMPTETimeType = 2;
    pub const kCVSMPTETimeType30: CVSMPTETimeType = 3;
    pub const kCVSMPTETimeType2997: CVSMPTETimeType = 4;
    pub const kCVSMPTETimeType2997Drop: CVSMPTETimeType = 5;
    pub const kCVSMPTETimeType60: CVSMPTETimeType = 6;
    pub const kCVSMPTETimeType5994: CVSMPTETimeType = 7;

    pub type CVSMPTETimeFlags = u32;

    pub const kCVSMPTETimeValid: CVSMPTETimeFlags = 1 << 0;
    pub const kCVSMPTETimeRunning: CVSMPTETimeFlags = 1 << 1;

    pub type CVDisplayLinkOutputCallback = unsafe extern "C" fn(
        display_link_out: *mut CVDisplayLink,
        // A pointer to the current timestamp. This represents the timestamp when the callback is called.
        current_time: *const CVTimeStamp,
        // A pointer to the output timestamp. This represents the timestamp for when the frame will be displayed.
        output_time: *const CVTimeStamp,
        // Unused
        flags_in: i64,
        // Unused
        flags_out: *mut i64,
        // A pointer to app-defined data.
        display_link_context: *mut c_void,
    ) -> i32;

    #[link(name = "CoreFoundation", kind = "framework")]
    #[link(name = "CoreVideo", kind = "framework")]
    #[allow(improper_ctypes, unknown_lints, clippy::duplicated_attributes)]
    unsafe extern "C" {
        pub fn CVDisplayLinkCreateWithActiveCGDisplays(
            display_link_out: *mut *mut CVDisplayLink,
        ) -> i32;
        pub fn CVDisplayLinkSetCurrentCGDisplay(
            display_link: &mut DisplayLinkRef,
            display_id: u32,
        ) -> i32;
        pub fn CVDisplayLinkSetOutputCallback(
            display_link: &mut DisplayLinkRef,
            callback: CVDisplayLinkOutputCallback,
            user_info: *mut c_void,
        ) -> i32;
        pub fn CVDisplayLinkStart(display_link: &mut DisplayLinkRef) -> i32;
        pub fn CVDisplayLinkStop(display_link: &mut DisplayLinkRef) -> i32;
        pub fn CVDisplayLinkRelease(display_link: *mut CVDisplayLink);
        pub fn CVDisplayLinkRetain(display_link: *mut CVDisplayLink) -> *mut CVDisplayLink;
    }

    impl DisplayLink {
        /// Apple docs: [CVDisplayLinkCreateWithCGDisplay](https://developer.apple.com/documentation/corevideo/1456981-cvdisplaylinkcreatewithcgdisplay?language=objc)
        pub unsafe fn new(
            display_id: CGDirectDisplayID,
            callback: CVDisplayLinkOutputCallback,
            user_info: *mut c_void,
        ) -> Result<Self> {
            unsafe {
                let mut display_link: *mut CVDisplayLink = 0 as _;

                let code = CVDisplayLinkCreateWithActiveCGDisplays(&mut display_link);
                anyhow::ensure!(code == 0, "could not create display link, code: {}", code);

                let mut display_link = DisplayLink::from_ptr(display_link);

                let code = CVDisplayLinkSetOutputCallback(&mut display_link, callback, user_info);
                anyhow::ensure!(code == 0, "could not set output callback, code: {}", code);

                let code = CVDisplayLinkSetCurrentCGDisplay(&mut display_link, display_id);
                anyhow::ensure!(
                    code == 0,
                    "could not assign display to display link, code: {}",
                    code
                );

                Ok(display_link)
            }
        }
    }

    impl DisplayLinkRef {
        /// Apple docs: [CVDisplayLinkStart](https://developer.apple.com/documentation/corevideo/1457193-cvdisplaylinkstart?language=objc)
        pub unsafe fn start(&mut self) -> Result<()> {
            unsafe {
                let code = CVDisplayLinkStart(self);
                anyhow::ensure!(code == 0, "could not start display link, code: {}", code);
                Ok(())
            }
        }

        /// Apple docs: [CVDisplayLinkStop](https://developer.apple.com/documentation/corevideo/1457281-cvdisplaylinkstop?language=objc)
        pub unsafe fn stop(&mut self) -> Result<()> {
            unsafe {
                let code = CVDisplayLinkStop(self);
                anyhow::ensure!(code == 0, "could not stop display link, code: {}", code);
                Ok(())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::renderer::MetalRenderer;

    #[test]
    fn frames_pause_only_when_gpui_neither_draws_nor_asks_again() {
        let renderer = test_renderer();
        let frames = ViewFrames::<TestTick, TestFetches>::with_fetches(
            TestFetches::default(),
            renderer.layer().unwrap(),
        );

        frames.begin_frame();
        assert!(
            !frames.end_frame(true),
            "a frame that drew keeps the link running"
        );

        frames.begin_frame();
        frames.wake();
        assert!(
            !frames.end_frame(false),
            "a wake during the update, like a throttled frame's retry, keeps it running"
        );

        frames.wake();
        frames.begin_frame();
        assert!(
            frames.end_frame(false),
            "a wake before the update was served by it"
        );

        frames.begin_frame();
        assert!(frames.end_frame(false), "an idle update pauses the link");
    }

    // Koyo: a window whose link ticks it, its own layer `renderer`'s, and what the link and the
    // fetches do.
    fn linked() -> (
        ViewFrames<TestTick, TestFetches>,
        Rc<TestTickState>,
        TestFetches,
        MetalRenderer,
    ) {
        let (renderer, fetches) = (test_renderer(), TestFetches::default());
        let frames = ViewFrames::with_fetches(fetches.clone(), renderer.layer().unwrap());
        let (tick, seen) = TestTick::new();
        frames.link(tick);
        (frames, seen, fetches, renderer)
    }

    #[test]
    fn a_fetcher_keeps_one_drawable_ready_and_fetches_the_next_once_one_is_drawn_into() {
        let (frames, tick, fetches, renderer) = linked();
        let (layer, size) = (renderer.layer().unwrap(), renderer.drawable_size());
        assert!(!frames.fetching(None), "a fetcher fetches nothing until it's first lent a drawable");
        frames.begin_frame();
        assert!(frames.lend(None, size).is_none(), "which has its first fetched");
        assert!(frames.fetching(None));
        assert!(!frames.give_back(None, None, false));
        assert!(frames.end_frame(false), "and the link rests while it's on its way");

        fetches.answer(&frames, layer, Some(next_drawable(&renderer)));
        assert!(!tick.is_paused(), "a drawable landing wakes the link");
        let lent = frames.lend(None, size);
        assert!(lent.is_some(), "whose tick lends it to the layer");
        assert!(!frames.give_back(None, lent, false), "one not drawn into");
        assert!(!frames.fetching(None), "is ready again, and nothing more is fetched");

        assert!(frames.lend(None, size).is_some());
        assert!(frames.give_back(None, None, false), "one drawn into");
        assert!(frames.fetching(None), "has the next fetched");
        assert!(frames.lend(None, size).is_none(), "which the layer waits for");
    }

    #[test]
    fn a_fetch_that_comes_back_empty_is_asked_again_once_the_layer_wants_a_drawable() {
        let (frames, tick, fetches, renderer) = linked();
        let (layer, size) = (renderer.layer().unwrap(), renderer.drawable_size());
        frames.begin_frame();
        assert!(frames.lend(None, size).is_none());
        assert!(frames.end_frame(false));

        fetches.answer(&frames, layer, None);
        assert!(tick.is_paused(), "nothing fetched wakes nothing");
        assert!(frames.lend(None, size).is_none());
        assert!(!frames.give_back(None, None, false));
        assert!(!frames.fetching(None), "a layer that wants no drawable fetches none");
        assert!(!frames.give_back(None, None, true));
        assert!(frames.fetching(None), "one that wants one has it fetched again");
    }

    #[test]
    fn what_a_fetch_lands_for_a_layer_that_left_goes_back_to_it_on_the_queue() {
        let (frames, tick, fetches, _window) = linked();
        let (surface, over) = (CompositionSurfaceId::default(), test_renderer());
        let layer = over.layer().unwrap();
        frames.add_layer(surface, layer);
        assert!(!frames.fetching(Some(surface)), "a layer joining the window fetches nothing yet");
        frames.begin_frame();
        assert!(frames.lend(Some(surface), over.drawable_size()).is_none());
        assert!(frames.end_frame(false));
        fetches.under_way(layer);

        frames.remove_layer(surface);
        let drawable = next_drawable(&over);
        let fetched = objc2::rc::Weak::from_retained(&drawable);
        fetches.answer(&frames, layer, Some(drawable));
        assert!(
            fetched.load().is_none() && tick.is_paused(),
            "the fetch of a layer that left lets go of its drawable, and wakes nothing"
        );

        frames.unlink();
        assert!(!tick.is_live() && !frames.is_lending(), "an unlinked window lends nothing");
    }

    #[test]
    fn a_held_link_rests_and_lends_nothing_until_it_is_released() {
        let (frames, tick, fetches, renderer) = linked();
        let (layer, size) = (renderer.layer().unwrap(), renderer.drawable_size());
        frames.begin_frame();
        assert!(frames.lend(None, size).is_none());
        fetches.answer(&frames, layer, Some(next_drawable(&renderer)));

        frames.hold();
        frames.wake();
        assert!(
            tick.is_live() && tick.is_paused() && !frames.is_lending(),
            "a held link rests, whatever wakes it"
        );
        frames.release();
        assert!(!tick.is_paused() && frames.is_lending(), "and ticks once released");
        assert!(
            frames.lend(None, size).is_none() && frames.fetching(None),
            "its fetchers fetch anew, what they had ready gone back to their layers"
        );
    }

    #[test]
    fn a_tick_is_dated_by_its_link_and_falls_back_to_its_receipt() {
        let received_at = Instant::now();
        assert_eq!(
            tick_instant(10.0, 10.25, received_at),
            received_at - Duration::from_millis(250)
        );
        for (timestamp, media_time) in [(10.5, 10.25), (f64::NAN, 10.25), (0.0, f64::INFINITY)] {
            assert_eq!(tick_instant(timestamp, media_time, received_at), received_at);
        }
    }
    #[test]
    fn host_timestamp_preserves_request_age_at_different_clock_rates() {
        let received_at = Instant::now();
        for (host_time, current_host_time, frequency, age) in [
            (4_000_000, 10_000_000, 1e9, Duration::from_millis(6)),
            (1_760_000, 2_000_000, 24e6, Duration::from_millis(10)),
        ] {
            let timestamp = timestamp(host_time);
            assert_eq!(
                frame_request_instant(Some(&timestamp), current_host_time, frequency, received_at),
                received_at - age,
            );
        }
    }

    #[test]
    fn invalid_host_timestamps_fall_back_to_receipt_time() {
        let received_at = Instant::now();
        let valid = timestamp(1_000);
        let mut missing_host_time = valid;
        missing_host_time.flags = 0;
        let mut unknown_version = valid;
        unknown_version.version = 1;
        for timestamp in [None, Some(&missing_host_time), Some(&unknown_version)] {
            assert_eq!(
                frame_request_instant(timestamp, 2_000, 1e9, received_at),
                received_at,
            );
        }
        assert_eq!(
            frame_request_instant(Some(&valid), 999, 1e9, received_at),
            received_at,
        );
        for frequency in [0.0, -1.0, f64::NAN, f64::INFINITY, f64::MIN_POSITIVE] {
            assert_eq!(
                frame_request_instant(Some(&valid), 2_000, frequency, received_at),
                received_at,
            );
        }
    }

    fn timestamp(host_time: u64) -> sys::CVTimeStamp {
        sys::CVTimeStamp {
            host_time,
            flags: sys::kCVTimeStampHostTimeValid,
            ..Default::default()
        }
    }
}
