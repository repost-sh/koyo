//! The pool's records of the harnesses as remote access keeps them (`docs/hosts.md` 5.2): each
//! device's record of each harness it has, with its version and bringing it to the pool's
//! (`koyo_daemon::harnesses::record`), followed through the gateway as `crate::pool_records`
//! follows a kind, for as long as the app runs. Add Host shows by them how the pool's harnesses
//! stand on the host it adds (`enrolment::agents`).

use std::collections::BTreeMap;
use std::path::Path;

use futures::StreamExt as _;
use futures::channel::mpsc::unbounded;
use gpui_kit::{App, Context};
use koyo_daemon::harnesses::record::{self, Had};
use koyo_gateway_control::GatewayDir;

use super::{RemoteAccess, remote_access};
use crate::blocking;
use crate::pool_records::{self, Heard, Said};

/// Follows the pool's records of the harnesses through the gateway of the data folder `data`,
/// into remote access, for as long as the app runs.
pub fn follow(data: &Path, cx: &mut App) {
    let dir = GatewayDir::in_data(data);
    let (heard, mut hearing) = unbounded();
    let following = blocking::thread("remote-access-harnesses", move |may| {
        pool_records::follow(&dir, record::KIND, &heard, may);
    });
    if let Err(error) = following {
        return log::error!("can't follow the pool's harnesses: {error}");
    }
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
    /// The pool's records of the harnesses, by name.
    pub fn harnesses(&self) -> &BTreeMap<String, Had> {
        &self.harnesses
    }

    /// Takes in what a follower of the pool's records of the harnesses heard: all of them, those
    /// taken since, or that the gateway can't be reached, when nothing is known of them.
    pub fn heard_harnesses(&mut self, heard: Heard, cx: &mut Context<Self>) {
        let said = match heard {
            Heard::Held(_, said) => {
                self.harnesses.clear();
                said
            }
            Heard::Taken(said) => said,
            Heard::Lost(_) => {
                self.harnesses.clear();
                Vec::new()
            }
        };
        for Said { name, bytes, .. } in said {
            match bytes.as_deref().and_then(Had::of) {
                Some(had) => self.harnesses.insert(name, had),
                None => self.harnesses.remove(&name),
            };
        }
        cx.notify();
    }
}
