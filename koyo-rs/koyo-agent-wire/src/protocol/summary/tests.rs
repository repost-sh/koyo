use serde_json::{Value, json};

use super::ThreadSummary;
use crate::protocol::model::Brief;

/// A summary as the host sends it, with `brief` as given: absent when `None`.
fn summary(brief: Option<Value>) -> Value {
    let mut summary = json!({"id": "0193a2f0-6c1e-7b3a-9f21-4d5e6f708192", "cwd": "/work/app",
        "title": "", "provider": "claude", "model": null, "effort": null, "fast": false,
        "permission": "full_access", "plan": false, "status": "working", "needs": null,
        "beside": {"subagents": 0, "tasks": 0}, "queued": 0, "unread": false, "tabOpen": true,
        "updatedAt": "2026-12-09T10:00:00.000Z", "said": null});
    if let Some(brief) = brief {
        summary["brief"] = brief;
    }
    summary
}

#[test]
fn a_summary_says_what_its_thread_was_made_for_and_one_from_before_briefs_says_nothing() {
    let briefed: ThreadSummary = serde_json::from_value(summary(Some(json!("environment")))).unwrap();
    assert_eq!(briefed.brief, Some(Brief::Environment));
    assert_eq!(serde_json::to_value(&briefed).unwrap(), summary(Some(json!("environment"))));
    let chat: ThreadSummary = serde_json::from_value(summary(Some(Value::Null))).unwrap();
    assert_eq!(chat.brief, None);
    let before: ThreadSummary = serde_json::from_value(summary(None)).unwrap();
    assert_eq!(before.brief, None);
    assert_eq!(serde_json::to_value(&before).unwrap(), summary(Some(Value::Null)));
}
