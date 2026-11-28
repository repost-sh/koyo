//! Pure row-derivation and inspection helpers for [`Timeline`](super::Timeline).

use koyo_agent::protocol::ids::ItemId;
use koyo_agent::protocol::model::{Delivered, ItemBody};
use koyo_agent::replica::Replica;
use koyo_agent::timeline::{Row, RowKind};

use crate::chat::rows::message_of;

/// Whether the host would let a chat go back: not a subagent's, nothing at work or waiting.
pub(in crate::chat) fn can_go_back(replica: &Replica) -> bool {
    replica.thread.parent.is_none() && replica.live().is_none() && replica.queued().next().is_none()
}

/// The rows of `rows` that head a section: the person's messages, but those that joined a run
/// someone else's prompt started, which is still what's answered.
pub(super) fn prompts(replica: &Replica, rows: &[Row]) -> Vec<usize> {
    let heads = |row: &Row| {
        message_of(&row.kind, replica).is_some_and(|(_, said)| said.delivered != Delivered::Steer)
    };
    (rows.iter().enumerate())
        .filter(|(_, row)| heads(row))
        .map(|(at, _)| at)
        .collect()
}

/// The item the live row in `rows` shows, and its place among the replica's items.
pub(super) fn running_item(replica: &Replica, rows: &[Row]) -> Option<(ItemId, usize)> {
    let item = rows.iter().rev().find_map(|row| match row.kind {
        RowKind::Live { item } => item,
        _ => None,
    })?;
    Some((replica.items.get(item)?.id.clone(), item))
}

/// What a person would copy of an item.
pub(super) fn said<'a>(replica: &'a Replica, id: &ItemId) -> Option<&'a str> {
    let item = replica.items.iter().rev().find(|held| held.id == *id)?;
    match &item.body {
        ItemBody::UserMessage(message) => Some(&message.text),
        ItemBody::Request(asked) => replica.plan(&asked.request_id),
        body => body.text(),
    }
}
