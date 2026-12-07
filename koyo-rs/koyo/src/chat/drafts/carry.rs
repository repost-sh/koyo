//! The drafts of new chats carried over from folders to ids, once, as the drafts are read at
//! launch (`docs/hosts.md` 3.2): the builds before kept a new chat's draft by its checkout's
//! folder, and it's kept by its worktree's id now; one of a worktree this machine's service
//! doesn't list goes. A thread's draft stays as it is.

use serde_json::Value;

use super::DraftOf;
use crate::place::before::{self, Naming};

#[cfg(test)]
mod tests;

/// What the builds before kept a new chat's draft under: its checkout's folder.
const BEFORE: &str = "newChat";

/// Carries `value`, the drafts as they're read, over with what `naming` names, if one is a new
/// chat's kept as the builds before kept it: whether one was.
pub(super) fn carried(value: &mut Value, naming: &Naming<'_>) -> bool {
    let Some(listed) = value.as_array_mut() else {
        return false;
    };
    if !listed.iter().any(|draft| folder_before(draft).is_some()) {
        return false;
    }
    listed.retain_mut(|draft| {
        let Some(folder) = folder_before(draft) else {
            return true;
        };
        let id = before::here(folder).and_then(|folder| naming.id_anywhere(&folder));
        let Some(of) = id.and_then(|id| serde_json::to_value(DraftOf::NewChatOf(id)).ok()) else {
            return false;
        };
        if let Some(kept) = draft.get_mut(0) {
            *kept = of;
        }
        true
    });
    true
}

/// The folder `draft`, a chat and its draft, keeps a new chat's draft under, as the builds before
/// did.
fn folder_before(draft: &Value) -> Option<&Value> {
    draft.get(0)?.get(BEFORE)
}
