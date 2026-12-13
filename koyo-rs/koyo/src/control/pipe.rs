//! A window pipe served as a control connection (design 1.1, hop 3): the connection the app
//! dialed back to the host a container's process asked on, joined there to that process, is
//! served as the control socket's connections are (`listener`), its caller held to the pipe's
//! seat and chat whatever its hello says (`Caller::held`). The chats hand it over once they've
//! checked the pipe (`chat::pipes`), as they can't reach app control themselves.

use std::thread;

use gpui_kit::App;
use koyo_app_control::transport::Connection;

use super::caller::Held;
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
    let held = Held { seat, chat };
    let connection = Connection::over(stream, read);
    let serving = thread::Builder::new()
        .name("app-control-pipe".into())
        .spawn(move || listener::serve(connection, Some(held), &requests));
    if let Err(error) = serving {
        log::error!("couldn't serve a window pipe: {error}");
    }
}
