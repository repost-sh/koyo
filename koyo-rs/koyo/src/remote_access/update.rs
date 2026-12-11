//! Another device asked to update to this Koyo's release (`docs/remote.md` 7.6): each step it
//! takes said as it takes it ([`Updating`]), how it ended, and what it would end when that held it.

use futures::StreamExt as _;
use futures::channel::mpsc::unbounded;
use gpui_kit::{Context, Task};
use koyo_gateway_control::update::Outcome;
use koyo_gateway_control::{DeviceId, Member};
use koyo_host::remote::Held;

use super::{RemoteAccess, Updating, work};
use crate::updates;

impl RemoteAccess {
    /// Asks `member` to update to this Koyo's release, ending what runs there if
    /// `end_terminals`: where it stands is [`updating`](Self::updating) of it, until the feed
    /// shows it back on this Koyo's wire number. Answers what it would end when it wasn't told it
    /// may, and did nothing.
    pub fn update(
        &mut self,
        member: Member,
        end_terminals: bool,
        cx: &mut Context<Self>,
    ) -> Task<Option<Held>> {
        let device = member.device;
        self.updating.insert(device, Updating::Asked);
        cx.notify();
        let (tell, mut told) = unbounded();
        let asking = work(cx, move |remote, may| {
            let artifacts = updates::host_artifacts(may).unwrap_or_default();
            let mut step = |step| drop(tell.unbounded_send(step));
            remote.update(&member, artifacts, end_terminals, &mut step, may)
        });
        cx.spawn(async move |this, cx| {
            while let Some(step) = told.next().await {
                let took = |this: &mut Self, cx: &mut Context<Self>| {
                    this.updating.insert(device, Updating::Step(step));
                    cx.notify();
                };
                this.update(cx, took).ok();
            }
            let updated = asking.await;
            let ended = this.update(cx, |this, cx| this.updated(device, updated, cx));
            ended.ok().flatten()
        })
    }

    /// `device`, asked to update, `updated` so: what it would end, if that held it.
    pub(super) fn updated(
        &mut self,
        device: DeviceId,
        updated: Result<Outcome, String>,
        cx: &mut Context<Self>,
    ) -> Option<Held> {
        let held = match updated {
            Ok(Outcome::Updated | Outcome::Current) => {
                self.updating.insert(device, Updating::Reconnecting);
                None
            }
            Ok(Outcome::Held { terminals, chats }) => {
                self.updating.remove(&device);
                Some(Held { terminals, chats })
            }
            Ok(Outcome::Failed(why)) | Err(why) => {
                log::warn!("remote access: {device} didn't update: {why}");
                self.updating.insert(device, Updating::Failed(why));
                None
            }
        };
        cx.notify();
        held
    }
}
