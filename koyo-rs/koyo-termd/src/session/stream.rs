//! The views attached to a session, each a client's stream of its own (`outbound::Lane`), by
//! their lanes' ids: attaching with a snapshot or a replay from the ring, fanning output out,
//! catching a lagging view up, and what each view types and how it's sized, which mark who
//! leads (`lead.rs`). A client may show the terminal in as many views as it has.

use std::collections::HashSet;
use std::sync::Arc;

use bytes::Bytes;
use koyo_proto::term::v1 as pb;
use koyo_term_control::{ActorKind, AttachMode, ClientKind, ErrorCode, ProtocolError, Size};
use koyo_term_engine::snapshot_format;

use super::cmd::{Attached, exited};
use super::{Session, control};
use crate::outbound::{HIGH_WATER, LOW_WATER, Lane, PIECE};

/// The most of the ring a view that restores no snapshot of this engine is sent in its place:
/// what its queue takes once it has drained, so it isn't behind again at once.
const REPLAY_BYTES: usize = HIGH_WATER - LOW_WATER;
use crate::request::Reply;

impl Session {
    pub(super) fn attach(
        &mut self,
        reply: Reply<()>,
        (size, mode, since_offset): (Option<Size>, AttachMode, Option<u64>),
        lane: &Arc<Lane>,
    ) {
        if let Some(Err(error)) = size.map(super::pin::sized) {
            return reply.err(error);
        }
        let client = Arc::clone(&reply.client);
        let size_before = self.record.size;
        let missed = self.missed(since_offset);
        client.attach(lane);
        log::info!(
            "{}: client {} attached on lane {}, {mode:?} at {size:?}",
            self.record.handle,
            client.id,
            lane.id
        );
        let since = self.stamp();
        let typed = (mode == AttachMode::Control && client.hello.kind == ClientKind::Mobile)
            .then_some(since);
        self.views.insert(
            lane.id,
            Attached {
                client,
                lane: Arc::clone(lane),
                mode,
                size,
                lagging: false,
                since,
                typed,
            },
        );
        self.refresh_observers();
        self.follow_lead();
        self.publish(false);
        if self.record.size == size_before
            && let Some((since, bytes)) = missed
        {
            lane.attached(&self.record, since);
            reply.ok(());
            if !bytes.is_empty() {
                self.send_output(lane.id, since, &Bytes::from(bytes));
            }
            return;
        }
        let offset = self.ring.end();
        lane.attached(&self.record, offset);
        reply.ok(());
        self.send_snapshot(lane.id, offset);
    }

    /// What a view attaching from `since` is sent of the output it missed, rather than a
    /// snapshot: the ring from there, when the ring still holds it.
    fn missed(&self, since: Option<u64>) -> Option<(u64, Vec<u8>)> {
        let since = since?;
        Some((since, self.ring.read(since, usize::MAX)?))
    }

    pub(super) fn detach(&mut self, lane: u64) {
        if let Some(attached) = self.views.remove(&lane) {
            log::info!(
                "{}: client {} detached lane {lane}",
                self.record.handle,
                attached.client.id
            );
            attached.lane.end();
            self.refresh_observers();
            self.follow_lead();
            self.publish(false);
        }
    }

    /// Detaches every view of the client `client_id`, whose session ended.
    pub(super) fn detach_client(&mut self, client_id: u32) {
        let lanes: Vec<u64> = (self.views.iter())
            .filter(|(_, attached)| attached.client.id == client_id)
            .map(|(lane, _)| *lane)
            .collect();
        for lane in lanes {
            self.detach(lane);
        }
    }

    /// How many clients show the terminal, in however many views.
    pub(super) fn clients_attached(&self) -> u32 {
        let clients: HashSet<u32> = (self.views.values())
            .map(|attached| attached.client.id)
            .collect();
        clients.len() as u32
    }

    pub(super) fn input(&mut self, lane: u64, bytes: &[u8]) {
        let Some(attached) = self.views.get(&lane) else {
            log::debug!("{}: input on lane {lane}, which isn't attached", self.record.handle);
            return;
        };
        let refused = if attached.mode != AttachMode::Control {
            Some(ProtocolError::new(
                ErrorCode::ControlRequired,
                "observers don't type; attach in control mode",
            ))
        } else if self.pty.is_none() {
            Some(exited())
        } else {
            None
        };
        let (client, view) = (Arc::clone(&attached.client), Arc::clone(&attached.lane));
        let passive = client.actor.kind == ActorKind::Human && control::is_passive(bytes);
        let refused = refused.or_else(|| {
            if passive {
                None
            } else {
                self.may_act(&client.actor).err()
            }
        });
        if let Some(error) = refused {
            self.log_refused_input(&client.actor, bytes, &error);
            view.refused(&error);
            return;
        }
        if !passive {
            self.status.input();
            self.commands.last_writer = Some(client.actor.clone());
            self.log_input(&client.actor, bytes);
        }
        if !control::is_passive(bytes) {
            self.typed_on(lane);
        }
        self.write_pty(bytes);
    }

    /// Text pasted in a view attached in control, refused as its input would be.
    pub(super) fn paste(&mut self, lane: u64, text: &str) {
        let Some(attached) = self.views.get(&lane) else {
            log::debug!("{}: a paste on lane {lane}, which isn't attached", self.record.handle);
            return;
        };
        let (mode, client, view) = (
            attached.mode,
            Arc::clone(&attached.client),
            Arc::clone(&attached.lane),
        );
        let refused = if mode != AttachMode::Control {
            Some(ProtocolError::new(
                ErrorCode::ControlRequired,
                "observers don't paste; attach in control mode",
            ))
        } else if self.pty.is_none() {
            Some(exited())
        } else if let Err(error) = self.may_act(&client.actor) {
            self.log_paste(&client.actor, text, Err(&error));
            Some(error)
        } else {
            None
        };
        if let Some(error) = refused {
            view.refused(&error);
            return;
        }
        self.commands.last_writer = Some(client.actor.clone());
        self.log_paste(&client.actor, text, Ok(()));
        let bytes = self.paste_bytes(text);
        self.status.input();
        self.typed_on(lane);
        self.write_pty(&bytes);
    }

    /// Keeps the size of a view attached in control, which sizes the terminal while it leads;
    /// a person's resize takes nothing from an agent. What's refused is said on the view.
    pub(super) fn resize(&mut self, lane: u64, size: Size) {
        let Some(attached) = self.views.get(&lane) else {
            log::debug!("{}: a size on lane {lane}, which isn't attached", self.record.handle);
            return;
        };
        let (mode, actor, view) = (
            attached.mode,
            attached.client.actor.clone(),
            Arc::clone(&attached.lane),
        );
        let refused = super::pin::sized(size)
            .and_then(|()| self.may_resize(&actor, Some((size.cols, size.rows))))
            .and_then(|()| match mode {
                AttachMode::Control => Ok(()),
                AttachMode::Observe => Err(ProtocolError::new(
                    ErrorCode::ControlRequired,
                    "observers don't size the terminal",
                )),
            });
        if let Err(error) = refused {
            return view.refused(&error);
        }
        if let Some(attached) = self.views.get_mut(&lane) {
            attached.size = Some(size);
        }
        self.settle_size(false);
    }

    /// What pasting `text` writes: line ends as carriage returns, as a keyboard sends them,
    /// bracketed when the program asked; the end marker can't appear inside the brackets.
    pub(super) fn paste_bytes(&self, text: &str) -> Vec<u8> {
        let text = text
            .replace("\r\n", "\r")
            .replace('\n', "\r")
            .replace("\x1b[201~", "");
        if self.engine.is_bracketed_paste() {
            format!("\x1b[200~{text}\x1b[201~").into_bytes()
        } else {
            text.into_bytes()
        }
    }

    /// One chunk of output, starting at `offset`, to every view attached.
    pub(super) fn fan_out(&mut self, offset: u64, body: &Bytes) {
        let lanes: Vec<u64> = self.views.keys().copied().collect();
        for lane in lanes {
            self.send_output(lane, offset, body);
        }
    }

    /// Queues `body` as output for one view; a view whose queue is full is marked lagging and
    /// told so, and gets a snapshot once it drains.
    fn send_output(&mut self, lane: u64, offset: u64, body: &Bytes) {
        let Some(attached) = self.views.get_mut(&lane) else {
            return;
        };
        if attached.lagging {
            return;
        }
        if !attached.lane.output(offset, body) {
            lag(attached);
            log::info!("{}: lane {lane} is lagging", self.record.handle);
        }
    }

    /// The engine's state as of `offset`, in pieces, for a view whose client's engine restores
    /// this daemon's snapshots; the ring replayed for one whose engine restores another's, or
    /// when the engine can't encode one.
    fn send_snapshot(&mut self, lane: u64, offset: u64) {
        let Some(attached) = self.views.get(&lane) else {
            return;
        };
        let format = attached.client.hello.snapshot_format.as_deref();
        let restores = format == Some(snapshot_format().as_str());
        let snapshot = if restores {
            self.engine.snapshot().map_err(|error| error.to_string())
        } else {
            Err("the client's engine restores another's".to_owned())
        };
        let snapshot = match snapshot {
            Ok(snapshot) => Bytes::from(snapshot),
            Err(why) => {
                log::info!("{}: no snapshot ({why}); replaying the ring instead", self.record.handle);
                let newest = self.ring.end().saturating_sub(REPLAY_BYTES as u64);
                let start = self.ring.start().max(newest);
                if let Some(bytes) = self.ring.read(start, usize::MAX) {
                    self.send_output(lane, start, &Bytes::from(bytes));
                }
                return;
            }
        };
        let Some(attached) = self.views.get_mut(&lane) else {
            return;
        };
        let of = snapshot.len().div_ceil(PIECE).max(1);
        for chunk in 0..of {
            let start = chunk * PIECE;
            let piece = pb::Snapshot {
                offset,
                chunk: chunk as u32,
                of: of as u32,
                data: snapshot.slice(start..(start + PIECE).min(snapshot.len())),
            };
            if !attached.lane.snapshot(piece) {
                lag(attached);
                return;
            }
        }
    }

    /// Lagging views whose queues drained get a fresh snapshot; views whose streams are gone
    /// are let go.
    pub(super) fn resume_lagging(&mut self) {
        let gone: Vec<u64> = (self.views.iter())
            .filter(|(_, attached)| attached.lane.is_closed())
            .map(|(lane, _)| *lane)
            .collect();
        for lane in gone {
            self.detach(lane);
        }
        let ready: Vec<u64> = (self.views.iter())
            .filter(|(_, attached)| attached.lagging && attached.lane.drained())
            .map(|(lane, _)| *lane)
            .collect();
        for lane in ready {
            if let Some(attached) = self.views.get_mut(&lane) {
                attached.lagging = false;
            }
            let offset = self.ring.end();
            log::info!(
                "{}: lane {lane} caught up; sending a snapshot",
                self.record.handle
            );
            self.send_snapshot(lane, offset);
        }
    }
}

/// Marks `attached` lagging: what's queued for it is dropped, and it's told.
fn lag(attached: &mut Attached) {
    attached.lagging = true;
    attached.lane.bump();
    attached.lane.lagging();
}
