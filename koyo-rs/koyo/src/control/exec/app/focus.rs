//! Bringing the window in front of whatever app the person is using: this Mac's to do, so it
//! takes its app from the Mac its call was lent.

use futures::channel::oneshot;
use koyo_app_control::ControlError;
use serde_json::Value;

use super::super::Exec;
use super::status_value;
use crate::control::seen::{Later, Seen, main_shell, update_shell};

/// Brings the window forward, opening it first when it's closed: then the answer comes once
/// its file is read and it's open, as it stands then.
pub(crate) fn focus(seen: &mut Seen) -> Exec {
    let cx = match seen.mac() {
        Ok(mac) => mac.app(),
        Err(refused) => return Exec::Ready(Err(refused)),
    };
    if main_shell(cx).is_some() {
        return Exec::Ready(focused(seen));
    }
    let (answer, answered) = oneshot::channel();
    crate::reopen_main_window(cx, move |opened, _| {
        let opened = opened.as_ref().map(|&()| ()).map_err(|error| {
            ControlError::internal(format!("Koyo couldn't open its window: {error:#}"))
        });
        let _ = answer.send(opened);
    });
    Exec::Later(seen.later(async move |later: &mut Later| {
        let opened = answered.await.unwrap_or_else(|_| {
            Err(ControlError::internal("Koyo didn't open its window."))
        });
        opened?;
        later.update(focused)
    }))
}

/// Brings the open window forward, and says how it stands.
fn focused(seen: &mut Seen) -> Result<Value, ControlError> {
    let cx = seen.mac()?.app();
    cx.activate(true);
    update_shell(cx, |_, window, _| window.activate_window())?;
    status_value(seen)
}
