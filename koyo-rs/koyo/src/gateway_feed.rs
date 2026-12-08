//! The pool as this device's gateway shows it, followed into the hosts registry
//! (`docs/remote.md` 5.1, 5.4, 6.8). Remote access on is the gateway running as a job; the app
//! never starts it, only connects to its socket, and follows its state, each snapshot whole, on a
//! thread of its own, connecting again after a wait that grows while it can't
//! (`hosts::Backoff`), and at once when remote access is read as on (`remote_access::Event::On`),
//! so the devices are listed as the switch goes on. The members that are hosts, those with an address, and not this device, are
//! the registry's members, each service of each reached through the gateway, with what the
//! devices list says of one behind; this machine is known by this device's key and called what
//! the gateway calls it. With no gateway to follow, as remote access is off, there are no
//! members, and this machine is "This Mac".

use std::io;
use std::path::Path;
use std::sync::mpsc::{Receiver, RecvTimeoutError, sync_channel};

use futures::StreamExt as _;
use futures::channel::mpsc::{UnboundedSender, unbounded};
use gpui_kit::App;
use koyo_agent::protocol::methods::{ClientKind, HelloParams};
use koyo_gateway_control::{Client, DeviceId, GatewayDir, Service, Snapshot};
use koyo_host::daemons::Daemon;
use koyo_host::remote;

use crate::blocking::{self, Blocking};
use crate::hosts::{self, Backoff, ChatConnector, Member};
use crate::remote_access::{Event, remote_access};

#[cfg(test)]
mod tests;

/// Follows the gateway of the data folder `data` into the hosts registry, for as long as the app
/// runs.
pub fn follow(data: &Path, cx: &mut App) {
    let gateway = match Daemon::gateway(data) {
        Ok(daemon) => GatewayDir::at(daemon.dir().root()),
        Err(error) => return log::error!("no gateway to follow: {error}"),
    };
    let (heard, mut hearing) = unbounded();
    let (look, asked) = sync_channel::<()>(1);
    let dir = gateway.clone();
    let watching = blocking::thread("gateway-feed", move |may| watch(&dir, &heard, &asked, may));
    if let Err(error) = watching {
        return log::error!("can't follow the gateway: {error}");
    }
    cx.subscribe(&remote_access(cx), move |_, event, _| {
        if matches!(event, Event::On) {
            look.try_send(()).ok();
        }
    })
    .detach();
    cx.spawn(async move |cx| {
        while let Some(snapshot) = hearing.next().await {
            cx.update(|cx| take(&gateway, snapshot.as_ref(), cx));
        }
    })
    .detach();
}

/// Follows the gateway in `dir`, saying each snapshot on `heard`, and `None` once it can't be
/// reached after it was, until the app stops listening, which the end of `look` says too. An ask
/// on `look` is for a gateway that isn't reached: one made while its feed was followed is
/// answered already, and is dropped as the feed ends.
fn watch(
    dir: &GatewayDir,
    heard: &UnboundedSender<Option<Snapshot>>,
    look: &Receiver<()>,
    may: Blocking<'_>,
) {
    let mut backoff = Backoff::default();
    let mut reached = false;
    loop {
        match Client::connect(dir).and_then(Client::watch) {
            Ok(snapshots) => {
                (backoff, reached) = (Backoff::default(), true);
                for snapshot in snapshots {
                    match snapshot {
                        Ok(snapshot) => {
                            if heard.unbounded_send(Some(snapshot)).is_err() {
                                return;
                            }
                        }
                        Err(error) => log::warn!("the gateway's feed ended: {error}"),
                    }
                }
                look.try_recv().ok();
            }
            Err(error) => {
                log::debug!("no gateway to follow: {error}");
                if std::mem::take(&mut reached) && heard.unbounded_send(None).is_err() {
                    return;
                }
            }
        }
        if !wait(look, &mut backoff, may) {
            return;
        }
    }
}

/// Waits before the gateway is reached again: as long as `backoff` says, or until `look` says
/// remote access was read as on, which is one ask however often it was read, and starts the
/// waits over. Whether to reach it again: not once the app stopped listening.
fn wait(look: &Receiver<()>, backoff: &mut Backoff, _: Blocking<'_>) -> bool {
    match look.recv_timeout(backoff.next()) {
        Ok(()) => {
            *backoff = Backoff::default();
            true
        }
        Err(RecvTimeoutError::Timeout) => true,
        Err(RecvTimeoutError::Disconnected) => false,
    }
}

/// Takes in what the gateway in `dir` showed, `snapshot`, or that it can't be reached: into the
/// hosts registry, and into remote access as Settings shows it (`crate::remote_access`).
fn take(dir: &GatewayDir, snapshot: Option<&Snapshot>, cx: &mut App) {
    let this = snapshot.map(|snapshot| (snapshot.status.device, snapshot.status.name.clone()));
    let members = snapshot.map(|snapshot| members_of(snapshot, dir));
    hosts::follow_pool(cx, this, members.unwrap_or_default());
    crate::remote_access::took(snapshot, cx);
}

/// The members of `snapshot` that are hosts, reached through the gateway in `dir`: those with an
/// address, which a phone hasn't, but this device, each with which of it and this device is
/// behind the other, if one is.
fn members_of(snapshot: &Snapshot, dir: &GatewayDir) -> Vec<Member> {
    (remote::listed(snapshot.members.clone()).into_iter())
        .filter(|listed| !listed.member.this_device && listed.member.address.is_some())
        .map(|listed| listed.member)
        .map(|member| Member {
            key: member.device,
            name: member.name.clone(),
            connected: member.connected,
            behind: member.behind.clone(),
            terminals: terminals(dir.clone(), member.device),
            chats: chats(dir.clone(), member.device),
            workspace: opened(dir.clone(), member.device, Service::Workspace),
        })
        .collect()
}

/// Reaches `host`'s terminal daemon through the gateway in `dir`.
fn terminals(dir: GatewayDir, host: DeviceId) -> koyo_term::Connector {
    opened(dir, host, Service::Terminals)
}

/// Reaches `service` on `host` through the gateway in `dir`: a stream that speaks its protocol,
/// as the terminal and workspace clients take one.
fn opened(
    dir: GatewayDir,
    host: DeviceId,
    service: Service,
) -> koyo_workspace_control::Connector {
    Box::new(move || {
        (Client::connect(&dir).and_then(|gateway| gateway.open(host, service)))
            .map_err(io::Error::other)
    })
}

/// Reaches `host`'s agent host through the gateway in `dir`, and says the app's hello.
fn chats(dir: GatewayDir, host: DeviceId) -> ChatConnector {
    let hello = HelloParams::new(ClientKind::App, env!("CARGO_PKG_VERSION"));
    Box::new(move || {
        let stream = (Client::connect(&dir).and_then(|gateway| gateway.open(host, Service::Chats)))
            .map_err(io::Error::other)?;
        koyo_agent::client::Client::over(stream, &hello)?.agreed()
    })
}
