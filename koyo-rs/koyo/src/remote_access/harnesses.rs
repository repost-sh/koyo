//! The pool's records of the harnesses as remote access keeps them (`docs/hosts.md` 5.2): each
//! device's record of each harness it has, with its version, and a host's of bringing Koyo's
//! copy to its main machine's (`koyo_daemon::harnesses::record`), followed through the gateway as
//! `crate::pool_records` follows them, for as long as the app runs. A chat on a host whose copy
//! of a harness isn't there says by them why Koyo couldn't put it there ([`RemoteAccess::bringing`]).

use std::path::Path;

use futures::StreamExt as _;
use gpui_kit::{App, Context};
use koyo_daemon::harnesses::Harness;
use koyo_daemon::harnesses::record::{self, Bringing, Had};
use koyo_gateway_control::{DeviceId, kinds};

use super::{RemoteAccess, looks, remote_access};
use crate::pool_records::{self, Heard, Said};

/// Follows the pool's records of the harnesses through the gateway of the data folder `data`,
/// into remote access, for as long as the app runs.
pub fn follow(data: &Path, cx: &mut App) {
    let Some(gateway) = pool_records::own_gateway(data) else {
        return;
    };
    let kinds = vec![kinds::HARNESS];
    let following = pool_records::follow("remote-access-harnesses", gateway, kinds, looks(cx));
    let Some(mut hearing) = following else {
        return;
    };
    cx.spawn(async move |cx| {
        while let Some(heard) = hearing.next().await {
            cx.update(|cx| {
                remote_access(cx).update(cx, |access, cx| access.heard_harnesses(heard, cx));
            });
        }
    })
    .detach();
}

impl RemoteAccess {
    /// Where the host `host` stands bringing Koyo's copy of `harness` to its main machine's
    /// version, as its own record of the harness says: under way, or stopped and why; none while
    /// there's nothing to bring it to, or nothing is known of it.
    pub fn bringing(&self, host: DeviceId, harness: Harness) -> Option<&Bringing> {
        self.harnesses.get(&record::name(&host, harness))?.bringing.as_ref()
    }

    /// Takes in what a follower of the pool's records of the harnesses heard: all of them, those
    /// taken since, or that the gateway can't be reached, when nothing is known of them.
    pub fn heard_harnesses(&mut self, heard: Heard, cx: &mut Context<Self>) {
        let said = match heard {
            Heard::Held(said) => {
                self.harnesses.clear();
                said
            }
            Heard::Taken(said) => said,
            Heard::Lost => {
                self.harnesses.clear();
                Vec::new()
            }
        };
        for Said { key, bytes } in said {
            let name = key.name.as_str();
            match bytes.as_deref().and_then(Had::of) {
                Some(had) => self.harnesses.insert(name.to_owned(), had),
                None => self.harnesses.remove(name),
            };
        }
        cx.notify();
    }
}
