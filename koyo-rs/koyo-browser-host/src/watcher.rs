//! A page's watcher, the renderer side of what a page tells the browser process of itself (its
//! canvas, its sound, its drawing again): as a page's main frame makes a script context, the
//! watcher's script runs in it, given a native `report` that sends the browser process a
//! process message of the watcher's name, with the one string it's given, if any. The script
//! is a function of `report`, which stays in its closure so the page never sees it, and takes
//! what it uses as it starts, before the page's own scripts run.

use cef::{
    CefString, Frame, ImplFrame, ImplListValue, ImplProcessMessage, ImplV8Context, ImplV8Handler,
    ImplV8Value, ProcessId, V8Context, V8Handler, V8Value, WrapV8Handler, process_message_create,
    rc::Rc, v8_value_create_function, wrap_v8_handler,
};
use std::os::raw::c_int;

/// Runs `script` in the context `frame` just made, if it's a page's main frame, its reports
/// sent as process messages named `name`.
pub(crate) fn install(frame: &Frame, context: &mut V8Context, script: &str, name: &'static str) {
    if frame.is_main() != 1 {
        return;
    }
    let mut watcher = None;
    let mut exception = None;
    let ran = context.eval(
        Some(&CefString::from(script)),
        Some(&CefString::from("")),
        0,
        Some(&mut watcher),
        Some(&mut exception),
    );
    let Some(watcher) = watcher.filter(|f| ran == 1 && f.is_function() == 1) else {
        return;
    };
    let mut handler = Report::new(frame.clone(), name);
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
        name: &'static str,
    }

    impl V8Handler {
        fn execute(
            &self,
            _name: Option<&CefString>,
            _object: Option<&mut V8Value>,
            arguments: Option<&[Option<V8Value>]>,
            _retval: Option<&mut Option<V8Value>>,
            _exception: Option<&mut CefString>,
        ) -> c_int {
            let Some(mut message) = process_message_create(Some(&CefString::from(self.name))) else {
                return 1;
            };
            let said = arguments
                .and_then(|args| args.first()?.as_ref())
                .filter(|value| value.is_string() == 1)
                .map(|value| CefString::from(&value.string_value()));
            if let (Some(said), Some(args)) = (said, message.argument_list()) {
                args.set_string(0, Some(&said));
            }
            if self.frame.is_valid() == 1 {
                self.frame.send_process_message(ProcessId::BROWSER, Some(&mut message));
            }
            1
        }
    }
}
