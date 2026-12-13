//! A window pipe served as a control connection: the connection the app dialed back to the host
//! a chat's process asked on, joined there to that process, is served as the control socket's
//! connections are (`listener`), its caller the chat its host named, in the worktree it named
//! (`Caller::piped`). The chats hand it over once they've dialed it (`chat::pipes`), as they
//! can't reach app control themselves.

use std::thread;

use gpui_kit::App;
use koyo_app_control::transport::Connection;

use super::caller::Piped;
use super::{Control, listener};
use crate::chat::Served;

/// Serves `served` until either end goes, on a thread of its own as the socket's are.
pub(crate) fn serve(served: Served, cx: &App) {
    let requests = Control::get(cx).requests.clone();
    let Served {
        stream,
        read,
        seat,
        chat,
    } = served;
    let piped = Piped { seat, chat };
    let connection = Connection::over(stream, read);
    let serving = thread::Builder::new()
        .name("app-control-pipe".into())
        .spawn(move || listener::serve(connection, Some(piped), &requests));
    if let Err(error) = serving {
        log::error!("couldn't serve a window pipe: {error}");
    }
}
