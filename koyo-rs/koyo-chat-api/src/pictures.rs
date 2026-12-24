//! The pictures of a chat: those its messages attach, its tools gave back and its answers show.
//! Each is a file of the host's, whose name no other has, so a picture is told from the rest by it.

use std::collections::{HashMap, HashSet};

use crate::ids::RunId;
use crate::model::{Attachment, Item, ItemBody};
use crate::replica::Replica;

/// The pictures `item` has, in order.
pub fn of(item: &Item) -> impl Iterator<Item = &Attachment> {
    let files: &[Attachment] = match &item.body {
        ItemBody::UserMessage(message) => &message.attachments,
        ItemBody::Tool(tool) => &tool.images,
        ItemBody::AssistantText(answer) => &answer.images,
        _ => &[],
    };
    files.iter().filter(|file| file.is_picture())
}

/// The pictures the tools of each run gave back, in order: what its work has once it's folded.
pub fn of_work(replica: &Replica) -> HashMap<RunId, Vec<Attachment>> {
    let mut work: HashMap<RunId, Vec<Attachment>> = HashMap::new();
    for item in &replica.items {
        if matches!(item.body, ItemBody::Tool(_)) && of(item).next().is_some() {
            work.entry(item.run_id.clone()).or_default().extend(of(item).cloned());
        }
    }
    work
}

/// Every picture `replica` holds, in the order its timeline shows them: its items', then those of
/// the messages that wait their turn.
pub fn held(replica: &Replica) -> impl Iterator<Item = &Attachment> {
    let waiting = (replica.queued()).flat_map(|run| &run.prompt.attachments);
    (replica.items.iter().flat_map(of)).chain(waiting.filter(|file| file.is_picture()))
}

/// The chat's pictures as its host `listed` them, however far back (`ThreadsPictures`), and after
/// them those of `held` that came since, each once.
pub fn every<'a>(
    listed: &'a [Attachment],
    held: impl Iterator<Item = &'a Attachment>,
) -> Vec<Attachment> {
    let mut known = HashSet::new();
    let every = listed.iter().chain(held);
    every
        .filter(|picture| known.insert(picture.file.as_str()))
        .cloned()
        .collect()
}
