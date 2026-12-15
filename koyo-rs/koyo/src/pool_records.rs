//! The pool's records of some kinds as this device's window follows them (`docs/hosts.md` 5.2):
//! through its gateway's own socket (`koyo.gateway.v1.GatewayService.FollowRecords`), every kind
//! in one call, on a thread of its own for as
//! long as the app runs, connecting again after a wait that grows while it can't
//! (`hosts::REACHING`), and at once when remote access is read as on (`remote_access::looks`).
//! The gateway is this machine's own ([`own_gateway`]), started when none runs, whether remote
//! access is on or off; while it can't be reached nothing is known of the kinds. The Claude
//! accounts (`accounts::pool`) and the harnesses (`remote_access`) are followed so.

use std::path::Path;
use std::sync::mpsc::{Receiver, RecvTimeoutError};

use futures::channel::mpsc::{UnboundedReceiver, UnboundedSender, unbounded};
use koyo_daemon::backoff::Backoff;
use koyo_gateway_control::{Followed, GatewayDir, Key, Kind, OwnGateway, Record};
use koyo_host::daemons::Daemon;

use crate::blocking::{self, Blocking};
use crate::hosts::REACHING;

/// A record as a follower hears it: its key, and what it says, `None` when it's removed or went
/// with its device.
#[derive(Clone, Debug, PartialEq)]
pub struct Said {
    pub key: Key,
    pub bytes: Option<Vec<u8>>,
}

impl Said {
    fn of(record: &Record) -> Said {
        Said {
            key: record.key().clone(),
            bytes: record.value().bytes().map(<[u8]>::to_vec),
        }
    }
}

/// What a follower heard of the gateway.
pub enum Heard {
    /// The records of every kind followed the gateway holds, whole, as it was reached.
    Held(Vec<Said>),
    /// Records taken since.
    Taken(Vec<Said>),
    /// The gateway can't be reached: nothing is known of the kinds until it is.
    Lost,
}

/// The gateway of the data folder `data`, as this install runs it (`koyo_host::daemons`):
/// started when none runs, on no network while remote access is off. `None` when its command
/// can't be told, which is logged.
pub fn own_gateway(data: &Path) -> Option<OwnGateway> {
    let daemon = Daemon::gateway(data)
        .inspect_err(|error| log::error!("no gateway for the pool: {error}"))
        .ok()?;
    let command = daemon.command();
    Some(OwnGateway::new(
        GatewayDir::at(daemon.dir().root()),
        move || command.command(),
    ))
}

/// Follows the records of `kinds` through `gateway` on a thread called `name`, for as long as
/// the app runs, reaching it at once when `look` asks; what it hears comes on the receiver.
/// `None` when the thread couldn't be started, which is logged.
pub fn follow(
    name: &str,
    gateway: OwnGateway,
    kinds: Vec<Kind>,
    look: Receiver<()>,
) -> Option<UnboundedReceiver<Heard>> {
    let (heard, hearing) = unbounded();
    let following = blocking::thread(name, move |may| {
        watch(&gateway, &kinds, &heard, &look, may);
    });
    if let Err(error) = following {
        log::error!("can't follow the pool's records ({name}): {error}");
        return None;
    }
    Some(hearing)
}

/// Follows the records of `kinds` through `gateway`, saying what it heard on `heard`, until the
/// app stops listening, which the end of `look` says too. An ask on `look` is for a gateway that
/// isn't reached: one made while its records were followed is answered already, and is dropped
/// as they end.
fn watch(
    gateway: &OwnGateway,
    kinds: &[Kind],
    heard: &UnboundedSender<Heard>,
    look: &Receiver<()>,
    may: Blocking<'_>,
) {
    let mut backoff = REACHING;
    let mut reached = false;
    loop {
        let following = (gateway.connect().map_err(|error| error.to_string()))
            .and_then(|client| client.follow_records(kinds).map_err(|failure| failure.to_string()));
        match following {
            Ok((held, following)) => {
                (backoff, reached) = (REACHING, true);
                let held = held.iter().map(Said::of).collect();
                if heard.unbounded_send(Heard::Held(held)).is_err() {
                    return;
                }
                for followed in following {
                    let said = match followed {
                        Ok(Followed::Taken(records)) => records.iter().map(Said::of).collect(),
                        Ok(Followed::Dropped(keys)) => (keys.into_iter())
                            .map(|key| Said { key, bytes: None })
                            .collect(),
                        Err(error) => {
                            log::warn!("the pool's records stopped coming: {error}");
                            break;
                        }
                    };
                    if heard.unbounded_send(Heard::Taken(said)).is_err() {
                        return;
                    }
                }
                look.try_recv().ok();
            }
            Err(error) => log::debug!("the pool's records can't be followed: {error}"),
        }
        if std::mem::take(&mut reached) && heard.unbounded_send(Heard::Lost).is_err() {
            return;
        }
        if !wait(look, &mut backoff, may) {
            return;
        }
    }
}

/// Waits before a follower of the gateway reaches it again: as long as `backoff` says, or until
/// `look` says remote access was read as on (`remote_access::looks`), which starts the waits
/// over. Whether to reach it again: not once the app stopped listening.
pub fn wait(look: &Receiver<()>, backoff: &mut Backoff, _: Blocking<'_>) -> bool {
    match look.recv_timeout(backoff.next_wait()) {
        Ok(()) => {
            backoff.reset();
            true
        }
        Err(RecvTimeoutError::Timeout) => true,
        Err(RecvTimeoutError::Disconnected) => false,
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::sync_channel;

    use super::*;
    use crate::blocking::in_test;

    #[test]
    fn the_gateway_is_reached_at_once_when_remote_access_is_read_as_on_and_the_waits_start_over()
    {
        let (look, asked) = sync_channel(1);
        let mut backoff = REACHING;
        backoff.next_wait();
        look.try_send(()).unwrap();
        assert!(in_test(|may| wait(&asked, &mut backoff, may)));
        assert_eq!(backoff.next_wait(), REACHING.first(), "the waits start over");

        drop(look);
        assert!(
            !in_test(|may| wait(&asked, &mut backoff, may)),
            "the app stopped listening"
        );
    }
}
