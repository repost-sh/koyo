//! A size pinned on the terminal for every viewer: set by the app for the person or by a relay
//! for an agent, it wins over the views' sizes until it's unpinned, replaced, or the session
//! that set it goes. An agent's pin is a resize under
//! its lease and is logged as one; a person's takes nothing from an agent.

use koyo_term_control::{
    Actor, ActorKind, ErrorCode, Pinned, ProtocolError, Size, pin_cells_error,
};

use super::Session;
use super::cmd::exited;
use crate::request::Reply;

/// Whether `cols` × `rows` may be a terminal's size, opened, attached at, resized or pinned
/// to, for any client: no screen is wider or taller than `PIN_CELLS` has, and none narrower or
/// shorter is drawn. Answered where the request is carried out, so the caller hears why.
pub fn within(cols: u16, rows: u16) -> Result<(), ProtocolError> {
    pin_cells_error(cols, rows).map_or(Ok(()), |message| {
        Err(ProtocolError::new(ErrorCode::InvalidArgument, message))
    })
}

/// Whether `size` may be a terminal's ([`within`]).
pub fn sized(size: Size) -> Result<(), ProtocolError> {
    within(size.cols, size.rows)
}

impl Session {
    pub(super) fn pin(
        &mut self,
        reply: Reply<(Size, Option<Pinned>)>,
        cells: Option<(u16, u16)>,
    ) {
        if let Some((cols, rows)) = cells {
            if let Err(error) = within(cols, rows) {
                return reply.err(error);
            }
            if self.pty.is_none() {
                return reply.err(exited());
            }
        }
        let actor = reply.client.actor.clone();
        if let Err(error) = self.may_resize(&actor, cells) {
            return reply.err(error);
        }
        let pinned = cells.map(|(cols, rows)| Pinned {
            cols,
            rows,
            by: actor,
        });
        let news = pinned != self.record.pinned;
        let level = if pinned.is_some() == self.record.pinned.is_some() {
            log::Level::Debug
        } else {
            log::Level::Info
        };
        log::log!(level, "{}: pinned at {pinned:?}", self.record.handle);
        self.record.pinned = pinned;
        self.pinned_by = cells.map(|_| reply.client.id);
        self.settle_size(news);
        reply.ok((self.record.size, self.record.pinned.clone()));
    }

    /// The session `client_id` ended: the pin it set goes, and the views size the terminal
    /// again.
    pub(super) fn pin_gone(&mut self, client_id: u32) {
        if self.pinned_by != Some(client_id) {
            return;
        }
        log::info!(
            "{}: the pin went with client {client_id}",
            self.record.handle
        );
        self.pinned_by = None;
        self.record.pinned = None;
        self.settle_size(true);
    }

    /// Whether `actor` may size the terminal to `cells` (`None`: to fill the views), an
    /// agent's sizing logged as its resize; a person's sizes it as a window does, which
    /// isn't news.
    pub(super) fn may_resize(
        &mut self,
        actor: &Actor,
        cells: Option<(u16, u16)>,
    ) -> Result<(), ProtocolError> {
        let outcome = self.agent_may_act(actor);
        if actor.kind == ActorKind::Agent {
            let (command, action) = match cells {
                Some((cols, rows)) => (
                    format!("resize {cols}x{rows}"),
                    format!("resized to {cols}x{rows}"),
                ),
                None => (
                    "resize --fill".to_owned(),
                    "let it fill the views again".to_owned(),
                ),
            };
            self.log(actor, command, action, outcome.as_ref().copied());
        }
        outcome
    }
}
