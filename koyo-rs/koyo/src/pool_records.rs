//! The pool's records of a kind as this device's window follows them (`docs/hosts.md` 5.2):
//! through its gateway's local API, on a thread of its own for as long as the app runs,
//! connecting again after a wait that grows while it can't (`hosts::Backoff`); while the gateway
//! can't be reached nothing is known of the kind, as remote access is off. The Claude accounts
//! (`accounts::pool`) and the harnesses (`remote_access`) are followed so.

use std::time::Duration;

use futures::channel::mpsc::UnboundedSender;
use koyo_gateway_control::{Client, Followed, GatewayDir, Key, Kind, Record, Value};

use crate::blocking::Blocking;
use crate::hosts::Backoff;

/// A record as a follower hears it: its kind and name, and what it says, `None` when it's
/// removed or went with its device.
#[derive(Clone, Debug, PartialEq)]
pub struct Said {
    pub kind: String,
    pub name: String,
    pub bytes: Option<Vec<u8>>,
}

impl Said {
    fn of(record: &Record) -> Said {
        let bytes = match record.value() {
            Value::Bytes(bytes) => Some(bytes.as_slice().to_vec()),
            Value::Removed | Value::Contents { .. } => None,
        };
        Said::gone(record.key(), bytes)
    }

    fn gone(key: &Key, bytes: Option<Vec<u8>>) -> Said {
        Said {
            kind: key.kind.as_str().to_owned(),
            name: key.name.as_str().to_owned(),
            bytes,
        }
    }
}

/// What a follower heard of the gateway.
pub enum Heard {
    /// The records of a kind the gateway holds, whole, as it was reached.
    Held(&'static str, Vec<Said>),
    /// Records taken since.
    Taken(Vec<Said>),
    /// The gateway can't be reached: nothing is known of the kind until it is.
    Lost(&'static str),
}

/// Follows the records of `kind` through the gateway in `dir`, saying what it heard on `heard`,
/// until the app stops listening.
pub fn follow(
    dir: &GatewayDir,
    kind: &'static str,
    heard: &UnboundedSender<Heard>,
    may: Blocking<'_>,
) {
    let followed: Kind = match kind.parse() {
        Ok(followed) => followed,
        Err(error) => return log::error!("the pool's {kind} records can't be followed: {error}"),
    };
    let mut backoff = Backoff::default();
    let mut reached = false;
    loop {
        match Client::connect(dir).and_then(|client| client.follow(followed.clone())) {
            Ok((held, following)) => {
                (backoff, reached) = (Backoff::default(), true);
                let held = held.iter().map(Said::of).collect();
                if heard.unbounded_send(Heard::Held(kind, held)).is_err() {
                    return;
                }
                for followed in following {
                    let said = match followed {
                        Ok(Followed::Taken(records)) => records.iter().map(Said::of).collect(),
                        Ok(Followed::Dropped(keys)) => {
                            keys.iter().map(|key| Said::gone(key, None)).collect()
                        }
                        Err(error) => {
                            log::warn!("the pool's {kind} records stopped coming: {error}");
                            break;
                        }
                    };
                    if heard.unbounded_send(Heard::Taken(said)).is_err() {
                        return;
                    }
                }
            }
            Err(error) => log::debug!("the pool's {kind} records can't be followed: {error}"),
        }
        if std::mem::take(&mut reached) && heard.unbounded_send(Heard::Lost(kind)).is_err() {
            return;
        }
        pause(backoff.next(), may);
    }
}

/// Waits `wait` before the gateway is reached again.
fn pause(wait: Duration, _: Blocking<'_>) {
    std::thread::park_timeout(wait);
}
