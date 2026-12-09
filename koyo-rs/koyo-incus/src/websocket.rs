//! A websocket on Incus's socket, an exec's or the events': the connection asked for
//! (`http::upgrade`), once Incus has switched it as RFC 6455 4.1 asks.

use std::io;
use std::os::unix::net::UnixStream;

use tungstenite::handshake::client::generate_key;
use tungstenite::handshake::derive_accept_key;

use crate::http::{self, Response, Upgrade};
use crate::rest::{Target, refusal};
use crate::{Client, IncusError};

/// Joins the websocket at `target`, for the request `what`: its connection, and the bytes that
/// arrived after Incus's answer, the websocket's first.
pub(crate) fn join(
    client: &Client,
    what: &str,
    target: &Target,
) -> Result<(UnixStream, Vec<u8>), IncusError> {
    let key = generate_key();
    let upgrade = http::upgrade(&client.socket, target.as_str(), &key)
        .map_err(|error| IncusError::connection(what, &error))?;
    match upgrade {
        Upgrade::Switched {
            stream,
            response,
            early,
        } if switched(&response, &key) => Ok((stream, early)),
        Upgrade::Switched { .. } => Err(IncusError::answer(
            what,
            "a websocket handshake that doesn't follow RFC 6455",
        )),
        Upgrade::Refused(response) => Err(refusal(what, &response)),
    }
}

/// Whether Incus switched the connection to a websocket as RFC 6455 4.1 asks, its handshake
/// answering the key `key`.
fn switched(response: &Response, key: &str) -> bool {
    let upgrade = response
        .header("Upgrade")
        .is_some_and(|protocol| protocol.eq_ignore_ascii_case("websocket"));
    let connection = response.header("Connection").is_some_and(|options| {
        options
            .split(',')
            .any(|option| option.trim().eq_ignore_ascii_case("upgrade"))
    });
    let accept = derive_accept_key(key.as_bytes());
    let accepted = response.header("Sec-WebSocket-Accept") == Some(accept.as_str());
    upgrade && connection && accepted
}

/// `error` as the system error it is, or as one it isn't.
pub(crate) fn into_io(error: tungstenite::Error) -> io::Error {
    match error {
        tungstenite::Error::Io(error) => error,
        other => io::Error::other(other),
    }
}
