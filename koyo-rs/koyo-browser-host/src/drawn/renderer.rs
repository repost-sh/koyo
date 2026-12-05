//! The drawn watcher's renderer side: as a page's main frame makes a script context, a watcher
//! runs in it that hears the page made visible (`visibilitychange`) and tells the browser
//! process once the page has made a frame since, two animation frames on: the first begins the
//! frame, the second runs once it was made. A page shown again over and over before it drew is
//! told of once. It runs only as the page is shown, so a page left alone costs nothing.
//!
//! What it uses it takes as it starts, before the page's own scripts run, so a page that wraps
//! `requestAnimationFrame` isn't woken by it.
use super::TOLD;
use cef::{
    CefString, Frame, ImplFrame, ImplV8Context, ImplV8Handler, ImplV8Value, ProcessId, V8Context,
    V8Handler, V8Value, WrapV8Handler, process_message_create, rc::Rc, v8_value_create_function,
    wrap_v8_handler,
};
use std::os::raw::c_int;

/// The watcher, a function of the native one it reports through, which stays in its closure
/// so the page never sees it.
const WATCHER: &str = "(report) => { const frame = requestAnimationFrame.bind(window); \
let asked = false; \
const drew = () => { asked = false; report(); }; \
document.addEventListener('visibilitychange', () => { \
if (document.visibilityState !== 'visible' || asked) return; \
asked = true; frame(() => frame(drew)); }, { capture: true, passive: true }); }";

/// Runs the watcher in the context `frame` just made, if it's a page's main frame.
pub(crate) fn context_created(frame: &Frame, context: &mut V8Context) {
    if frame.is_main() != 1 {
        return;
    }
    let mut watcher = None;
    let mut exception = None;
    let ran = context.eval(
        Some(&CefString::from(WATCHER)),
        Some(&CefString::from("")),
        0,
        Some(&mut watcher),
        Some(&mut exception),
    );
    let Some(watcher) = watcher.filter(|f| ran == 1 && f.is_function() == 1) else {
        return;
    };
    let mut handler = Report::new(frame.clone());
    let Some(report) =
        v8_value_create_function(Some(&CefString::from("report")), Some(&mut handler))
    else {
        return;
    };
    let _ = watcher.execute_function_with_context(Some(context), None, Some(&[Some(report)]));
}

wrap_v8_handler! {
    struct Report {
        frame: Frame,
    }

    impl V8Handler {
        fn execute(
            &self,
            _name: Option<&CefString>,
            _object: Option<&mut V8Value>,
            _arguments: Option<&[Option<V8Value>]>,
            _retval: Option<&mut Option<V8Value>>,
            _exception: Option<&mut CefString>,
        ) -> c_int {
            let Some(mut message) = process_message_create(Some(&CefString::from(TOLD))) else {
                return 1;
            };
            if self.frame.is_valid() == 1 {
                self.frame.send_process_message(ProcessId::BROWSER, Some(&mut message));
            }
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::WATCHER;

    /// The watcher says the page drew only once it's visible, a frame on, and once for a run
    /// of shows before it drew.
    #[test]
    fn the_watcher_waits_for_a_frame_of_the_page_shown() {
        assert!(WATCHER.contains("visibilityState !== 'visible' || asked"));
        assert!(WATCHER.contains("frame(() => frame(drew))"));
    }
}
