//! A window pipe served as a connection to app control: the connection the app dialed back to
//! the host a chat's process asked on, joined there to that process, is served as the control
//! socket's connections are (`serve`), its sessions the chat its host named, in the worktree it
//! named (`Caller::piped`). The chats hand it over once they've dialed it (`chat::pipes`), as
//! they can't reach app control themselves.

use gpui_kit::App;

use super::Control;
use super::caller::Piped;
use super::rpc::Reached;
use crate::chat::Served;

/// Serves `served` until either end goes.
pub(crate) fn serve(served: Served, cx: &App) {
    let Served { pipe, seat, chat } = served;
    let reached = Reached::Window(Piped { seat, chat });
    if let Err(error) = Control::get(cx).server.accepted().hand(pipe, reached) {
        log::error!("couldn't serve a window pipe: {error}");
    }
}
