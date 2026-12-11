//! The pool as this device's gateway shows it, followed into the hosts registry
//! (`docs/remote.md` 5.1, 5.4, 6.8). The gateway runs whether remote access is on or off, started
//! when none runs (`pool_records::own_gateway`), and is on the network only while it's on, as
//! each snapshot says (`Listening::Off`). The app follows its state, each snapshot whole, on a
//! thread of its own, connecting again after a wait that grows while it can't
//! (`hosts::REACHING`), and at once when remote access is read as on (`remote_access::looks`),
//! so the devices are listed as the switch goes on. The members that are hosts, those with an
//! address, and not this device, are the registry's members, each service of each reached
//! through the gateway, with what the devices list says of one behind; this machine is known by
//! this device's key and called what the gateway calls it. While the gateway is on no network,
//! as remote access is off, or can't be reached, there are no members, and this machine is
//! "This Mac"; which hosts the pool has is followed whenever the gateway answers, on the network
//! or not, so a server removed from it leaves the window either way (`hosts::Pool`).

use std::io;
use std::path::Path;
use std::sync::mpsc::Receiver;

use futures::StreamExt as _;
use futures::channel::mpsc::{UnboundedSender, unbounded};
use gpui_kit::App;
use koyo_agent::protocol::methods::{ClientKind, HelloParams};
use koyo_gateway_control::{
    Client, DeviceId, GatewayDir, Listening, OwnGateway, Service, Snapshot,
};
use koyo_host::remote;

use crate::blocking::{self, Blocking};
use crate::hosts::{self, ChatConnector, Member, Pool, REACHING};
use crate::pool_records::{own_gateway, wait};
use crate::remote_access::looks;

#[cfg(test)]
mod tests;

/// Follows the gateway of the data folder `data` into the hosts registry, for as long as the app
/// runs.
pub fn follow(data: &Path, cx: &mut App) {
    let Some(gateway) = own_gateway(data) else {
        return;
    };
    let (heard, mut hearing) = unbounded();
    let asked = looks(cx);
    let dir = gateway.dir().clone();
    let watching =
        blocking::thread("gateway-feed", move |may| watch(&gateway, &heard, &asked, may));
    if let Err(error) = watching {
        return log::error!("can't follow the gateway: {error}");
    }
    cx.spawn(async move |cx| {
        while let Some(snapshot) = hearing.next().await {
            cx.update(|cx| take(&dir, snapshot.as_ref(), cx));
        }
    })
    .detach();
}

/// Follows `gateway`, saying each snapshot on `heard`, and `None` once it can't be reached after
/// it was, until the app stops listening, which the end of `look` says too. An ask on `look` is
/// for a gateway that isn't reached: one made while its feed was followed is answered already,
/// and is dropped as the feed ends.
fn watch(
    gateway: &OwnGateway,
    heard: &UnboundedSender<Option<Snapshot>>,
    look: &Receiver<()>,
    may: Blocking<'_>,
) {
    let mut backoff = REACHING;
    let mut reached = false;
    loop {
        match gateway.connect().and_then(Client::watch) {
            Ok(snapshots) => {
                (backoff, reached) = (REACHING, true);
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

/// Takes in what the gateway in `dir` showed, `snapshot`, or that it can't be reached: into the
/// hosts registry, and into remote access as Settings shows it (`crate::remote_access`).
fn take(dir: &GatewayDir, snapshot: Option<&Snapshot>, cx: &mut App) {
    hosts::follow_pool(cx, snapshot.map(|snapshot| pool_of(snapshot, dir)));
    crate::remote_access::took(snapshot, cx);
}

/// The pool as `snapshot` of the gateway in `dir` shows it: while it's on the network, this
/// device, by its key and its name, and the pool's other hosts; while it's on no network, as
/// remote access is off, the keys of the pool's other hosts alone.
fn pool_of(snapshot: &Snapshot, dir: &GatewayDir) -> Pool {
    if snapshot.status.listening == Listening::Off {
        let keys = (snapshot.members.iter()).filter(|member| is_host(member));
        return Pool::Off(keys.map(|member| member.device).collect());
    }
    let status = &snapshot.status;
    Pool::On {
        this: (status.device, status.name.clone()),
        members: members_of(snapshot, dir),
    }
}

/// Whether the pool's `member` is one of its other hosts: one with an address, which a phone
/// hasn't, but this device.
fn is_host(member: &koyo_gateway_control::Member) -> bool {
    !member.this_device && member.address.is_some()
}

/// The members of `snapshot` that are hosts ([`is_host`]), reached through the gateway in `dir`,
/// each with which of it and this device is behind the other, if one is.
fn members_of(snapshot: &Snapshot, dir: &GatewayDir) -> Vec<Member> {
    (remote::listed(snapshot.members.clone()).into_iter())
        .filter(|listed| is_host(&listed.member))
        .map(|listed| listed.member)
        .map(|member| Member {
            key: member.device,
            name: member.name.clone(),
            system: member.system,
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
