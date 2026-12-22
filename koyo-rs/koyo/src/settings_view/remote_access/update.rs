//! When a device asked to update would end its terminals or its chats at work (`docs/remote.md`
//! 7.6): the question, naming them, as the app's own update asks before it stops chats. Update
//! Now asks again, told to go ahead; Later leaves the device as it is.

use gpui_kit::{App, Window};
use koyo_gateway_control::Member;
use koyo_host::remote::Held;

use super::ask_to_update;
use crate::modal::{self, Confirm, Tone};

/// Asks over `window` whether to update `member` though it ends what `held` names.
pub(super) fn ask(member: Member, held: &Held, window: &mut Window, cx: &mut App) {
    let question = Confirm {
        title: format!("Update {}?", member.name),
        text: ending(&member.name, held),
        yes: "Update Now",
        no: "Later",
        tone: Tone::Danger,
    };
    modal::confirm(question, move |cx| ask_to_update(member, true, cx), window, cx);
}

/// What updating `name` ends there, as `held` names it: "Updating koyo-studio ends the
/// terminals running there: build, serve; and the chats at work there: Fix the login."
pub(super) fn ending(name: &str, held: &Held) -> String {
    let terminals: Vec<&str> = (held.terminals.iter())
        .map(|terminal| terminal.title.as_str())
        .collect();
    let mut ends = Vec::new();
    if !terminals.is_empty() {
        ends.push(format!(
            "the terminals running there: {}",
            terminals.join(", ")
        ));
    }
    if !held.chats.is_empty() {
        ends.push(format!(
            "the chats at work there: {}",
            held.chats.join(", ")
        ));
    }
    format!("Updating {name} ends {}.", ends.join("; and "))
}
