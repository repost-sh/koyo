//! The drafts a released build kept, a new chat's by its checkout's folder, carried over to the
//! worktree's id as the first launch with this one reads them, and written again so the next
//! launch reads them as they are.

use std::path::Path;

use koyo_agent::protocol::ids::ThreadId;
use serde_json::{Value, json};

use super::super::{DraftOf, Drafts, FILE, open};
use crate::blocking::in_test;
use crate::place::before::stand_in::{Asked, FEAT, GONE, id, read_json, write_json};
use crate::test_support::scratch;

fn open_with(folder: &Path, asked: &Asked) -> Drafts {
    in_test(|may| open(Some(folder), &asked.naming(), may))
}

fn draft(text: &str) -> Value {
    json!({ "text": text, "cursor": 0, "attachments": [] })
}

#[test]
fn a_new_chats_draft_kept_by_its_folder_is_kept_by_its_worktrees_id() {
    let folder = scratch("carry-drafts");
    let path = folder.join(FILE);
    write_json(&path, &json!([
        [{ "newChat": FEAT }, draft("hi")],
        [{ "newChat": GONE }, draft("gone")],
        [{ "thread": "t1" }, draft("so")],
    ]));
    let asked = Asked::default();
    let drafts = open_with(&folder, &asked);
    let text = |of: &DraftOf| drafts.kept.get(of).map(|draft| draft.text.as_str());
    assert_eq!(text(&DraftOf::NewChatOf(id("feat"))), Some("hi"));
    assert_eq!(text(&DraftOf::Thread(ThreadId("t1".into()))), Some("so"), "a thread's as it was");
    assert_eq!(drafts.kept.len(), 2, "a worktree this machine doesn't list takes its draft");
    let written = read_json(&path);
    let kept = |of: Value| written.as_array().unwrap().iter().any(|draft| draft[0] == of);
    assert!(kept(json!({ "newChatOf": "feat" })) && kept(json!({ "thread": "t1" })), "{written}");

    let written = std::fs::read(&path).unwrap();
    let again = Asked::default();
    assert_eq!(open_with(&folder, &again).kept, drafts.kept);
    assert!(again.asked().is_empty(), "carried already, nothing's asked");
    assert_eq!(std::fs::read(&path).unwrap(), written, "nor written again");
}
