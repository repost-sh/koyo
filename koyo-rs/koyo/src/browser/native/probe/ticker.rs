//! `tick`: windows nothing shows counted as seen and drawn all the same, or no longer. `AppKit`
//! calls every window on the agent desktop not visible, and GPUI starts no display link for one
//! macOS calls covered, so the test app there gets no frame of the display's. While ticking,
//! its windows count as seen for what the app does ([`crate::sight`]), and the probe stands in
//! for the display: 60 times a second it has each window drawn at once
//! (`gpui_macos::FrameAtOnce`), which GPUI does only when anything in it changed. An app whose
//! windows are all covered is put in App Nap a while on, which held the ticks to about nine a
//! second, as a timer of a napping app is; one a person sees isn't, so while ticking the app
//! says it's doing what a person waits on (`NSProcessInfo`'s activity). `awake on|off` holds
//! it out of App Nap without ticks, for measuring an idle app as a person's on screen idles.

use std::cell::{Cell, RefCell};
use std::time::{Duration, Instant};

use gpui_kit::{App, AsyncApp};
use objc2::rc::Retained;
use objc2::runtime::{NSObjectProtocol, ProtocolObject};
use objc2_foundation::{NSActivityOptions, NSProcessInfo, NSString};

/// How often the windows are offered a frame while ticking: a 60 Hz display's refresh.
const EVERY: Duration = Duration::from_micros(16_667);

thread_local! {
    /// Whether the ticks run: from the `tick` that turns them on to the first tick after
    /// they're turned off, so they wake nothing while off.
    static RUNNING: Cell<bool> = const { Cell::new(false) };
    /// How many frames the ticks have offered the windows, since the app started.
    static OFFERED: Cell<u64> = const { Cell::new(0) };
    /// The activity that keeps the app out of App Nap while ticking or asked to.
    static ACTIVITY: RefCell<Option<Retained<ProtocolObject<dyn NSObjectProtocol>>>> =
        const { RefCell::new(None) };
    /// Whether `awake on` asked for the app to be kept out of App Nap.
    static AWAKE: Cell<bool> = const { Cell::new(false) };
}

/// `awake on|off`: the app kept out of App Nap, as a person seeing it would, ticks or none.
pub(super) fn awake(rest: &str) -> String {
    AWAKE.set(rest.trim() == "on");
    hold();
    format!("awake {}", AWAKE.get())
}

/// Holds the app out of App Nap while ticking or asked to, else lets it nap again.
fn hold() {
    let info = NSProcessInfo::processInfo();
    let want = AWAKE.get() || crate::sight::unseen_counts();
    if want == ACTIVITY.with_borrow(Option::is_some) {
        return;
    }
    if let Some(held) = ACTIVITY.take() {
        // SAFETY: an activity this thread began, ended once.
        unsafe { info.endActivity(&held) };
        return;
    }
    let options = NSActivityOptions::UserInitiated | NSActivityOptions::LatencyCritical;
    let reason = NSString::from_str("the probe has the app as a person seeing it would");
    ACTIVITY.set(Some(info.beginActivityWithOptions_reason(options, &reason)));
}

/// How many frames the ticks have offered the windows so far: `fps` counts them over its span.
#[cfg(feature = "profiler")]
pub(super) fn offered() -> u64 {
    OFFERED.get()
}

/// Turns the ticks on, or off when they're on.
pub(super) fn tick(cx: &mut App) -> String {
    let on = !crate::sight::unseen_counts();
    crate::sight::count_unseen(on);
    hold();
    if on {
        super::look::draw_unseen();
        run(cx);
    }
    if let Some((_, shell)) = crate::control::main_shell(cx) {
        shell.update(cx, |_, cx| cx.notify());
    }
    format!("ticking {on}")
}

/// Offers the windows a frame each refresh until the ticks are turned off, unless that runs:
/// on a display's cadence, a refresh every [`EVERY`] whatever a draw took, and one missed while
/// a draw ran too long is missed, as a display's is.
fn run(cx: &mut App) {
    if RUNNING.replace(true) {
        return;
    }
    cx.spawn(async move |cx: &mut AsyncApp| {
        let mut next = Instant::now();
        loop {
            next += EVERY;
            let now = Instant::now();
            while next < now {
                next += EVERY;
            }
            cx.background_executor().timer(next.saturating_duration_since(now)).await;
            if !crate::sight::unseen_counts() {
                break;
            }
            let windows: Vec<_> = cx.update(|cx| {
                (cx.windows().into_iter())
                    .filter_map(|handle| {
                        let at_once = handle.update(cx, |_, window, _| gpui_macos::FrameAtOnce::of(window));
                        at_once.ok().flatten()
                    })
                    .collect()
            });
            OFFERED.set(OFFERED.get() + 1);
            for window in windows {
                window.draw();
            }
        }
        RUNNING.set(false);
    })
    .detach();
}
