//! The local socket (`docs/remote.md` 5.1): this user's processes work the gateway through it,
//! reach a service on another host by turning their connection into a pipe to it, follow the
//! gateway's state by handing their connection to the feed, and have another host update,
//! following what it says. They write, read and follow the pool's records and their contents
//! through it too (`docs/hosts.md` 5.2); a write whose contents don't come whole ends the
//! connection once it's answered, as what follows on it can't be read.

use std::io::Read as _;
use std::os::unix::net::UnixStream;
use std::sync::Arc;

use koyo_gateway_control::framing::{self, FrameError};
use koyo_gateway_control::{
    DAEMON_VERSION, Failure, Intent, Kind, LocalHello, Page, Put, Record, Request, Value, Welcome,
    Write, Writes,
};
use serde::Serialize;

use crate::gateway::{Event, Gateway, Over, Writing};
use crate::{contents, dialer, forward, updating};

/// Serves one local connection of this user's (`koyo_daemon::serve` drops any other) until it
/// ends, or becomes a pipe. A request that ends the daemon, `Stop` or removing this very
/// device, is answered before it acts, as the daemon can't answer once it's gone.
pub fn serve(gateway: &Arc<Gateway>, stream: &UnixStream) {
    if let Err(error) = requests(gateway, stream) {
        log::debug!("a local connection ended: {error}");
    }
}

fn requests(gateway: &Arc<Gateway>, stream: &UnixStream) -> Result<(), FrameError> {
    let hello: LocalHello = framing::read(stream)?;
    framing::write(
        stream,
        &Welcome {
            version: DAEMON_VERSION,
            release: gateway.config.release.to_string(),
        },
    )?;
    loop {
        let request: Request = match framing::read(stream) {
            Ok(request) => request,
            Err(FrameError::Closed) => return Ok(()),
            Err(error) => return Err(error),
        };
        if hello.version != DAEMON_VERSION && request != Request::Stop {
            reply::<()>(
                stream,
                &Err(Failure::OtherVersion {
                    daemon: DAEMON_VERSION,
                }),
            )?;
            continue;
        }
        match request {
            Request::Status => reply(stream, &Ok(gateway.status()))?,
            Request::MintCode { lifetime, records } => {
                reply(stream, &gateway.mint(lifetime, records))?;
            }
            Request::Join {
                address,
                code,
                follows,
            } => {
                reply(stream, &dialer::join(gateway, address, code, follows))?;
            }
            Request::Pool => reply(stream, &Ok(gateway.members()))?,
            Request::Remove { device } if device == gateway.device() => {
                let replied = reply(stream, &Ok(()));
                gateway.removed_self();
                return replied;
            }
            Request::Remove { device } => reply(stream, &gateway.remove(device))?,
            Request::Stop => {
                log::info!("asked to stop");
                let replied = reply(stream, &Ok(()));
                gateway.send(Event::Stop);
                return replied;
            }
            Request::Connect { host, service } => {
                match dialer::reach(gateway, host, Intent::Service(service)) {
                    Ok(wire) => {
                        reply(stream, &Ok(()))?;
                        forward::pipe(gateway, host, &wire, stream);
                        return Ok(());
                    }
                    Err(failure) => reply::<()>(stream, &Err(failure))?,
                }
            }
            Request::Watch => return watch(gateway, stream),
            Request::Update { host, request } => match dialer::update(gateway, host, request) {
                Ok(wire) => {
                    reply(stream, &Ok(()))?;
                    updating::relay(host, &wire, stream);
                    return Ok(());
                }
                Err(failure) => reply::<()>(stream, &Err(failure))?,
            },
            Request::StayAwake { on } => reply(stream, &gateway.set_stay_awake(on))?,
            Request::Write => {
                let (written, whole) = write(gateway, stream);
                match written {
                    Ok(records) => {
                        reply(stream, &Ok(()))?;
                        for page in Page::all(&records) {
                            framing::write(stream, &page)?;
                        }
                    }
                    Err(failure) => reply::<()>(stream, &Err(failure))?,
                }
                if !whole {
                    return Ok(());
                }
            }
            Request::Records { kind } => read(gateway, stream, &kind)?,
            Request::Follow { kinds } => return follow(gateway, stream, kinds),
            Request::Contents { sha256 } => contents::read_local(gateway, stream, sha256)?,
        }
    }
}

/// Writes the records the [`Writes`] pages on `stream` say, their contents taken from it too,
/// together: the record of each key held now, and whether all the write sent came whole.
fn write(gateway: &Arc<Gateway>, stream: &UnixStream) -> (Result<Vec<Record>, Failure>, bool) {
    let mut writings = Vec::new();
    loop {
        let page: Writes = match framing::read(stream) {
            Ok(page) => page,
            Err(error) => {
                let failure = Failure::Failed(format!("the records to write didn't come: {error}"));
                return (Err(failure), false);
            }
        };
        for Write { key, put } in page.writes {
            let (value, contents) = match put {
                Put::Bytes(bytes) => (Value::Bytes(bytes), None),
                Put::Removed => (Value::Removed, None),
                Put::Contents { size, executable } => {
                    match contents::take_local(gateway, stream, size) {
                        Ok((whole, sha256)) => {
                            let value = Value::Contents {
                                sha256,
                                size,
                                executable,
                            };
                            (value, Some(whole))
                        }
                        Err(detail) => return (Err(Failure::Failed(detail)), false),
                    }
                }
            };
            writings.push(Writing {
                key,
                value,
                contents,
                changed: None,
                over: Over::Held,
            });
        }
        if page.last {
            return (gateway.write_records(writings), true);
        }
    }
}

/// Answers a read of the records of `kind`: `()`, then them, a page at a time.
fn read(gateway: &Gateway, stream: &UnixStream, kind: &Kind) -> Result<(), FrameError> {
    let records = gateway.records_of(kind);
    reply(stream, &Ok(()))?;
    for page in Page::all(&records) {
        framing::write(stream, &page)?;
    }
    Ok(())
}

/// Hands the connection to the followers of records (`following`), which answer the `Follow`
/// with the records of `kinds` held, then send each change, until the connection ends. The
/// client sends nothing more: whatever it does send ends the connection too.
fn follow(gateway: &Gateway, stream: &UnixStream, kinds: Vec<Kind>) -> Result<(), FrameError> {
    let kinds = kinds.into_iter().collect();
    let id = gateway.follow_records_to(kinds, stream.try_clone()?)?;
    let mut reading = stream;
    let ended = reading.read(&mut [0u8; 1]);
    gateway.following.unfollow(id);
    ended.map(drop).map_err(FrameError::from)
}

/// Hands the connection to the feed, which answers the `Watch` with the state and sends it
/// again on every change, until the connection ends. The client sends nothing more: whatever it
/// does send ends the connection too.
fn watch(gateway: &Gateway, stream: &UnixStream) -> Result<(), FrameError> {
    let id = gateway.feed.watch(stream.try_clone()?)?;
    let mut reading = stream;
    let ended = reading.read(&mut [0u8; 1]);
    gateway.feed.unwatch(id);
    ended.map(drop).map_err(FrameError::from)
}

fn reply<T: Serialize>(stream: &UnixStream, result: &Result<T, Failure>) -> Result<(), FrameError> {
    framing::write(stream, result)
}
