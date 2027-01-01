use serde_json::{Value, json};

use super::{Brief, Thread};
use crate::methods::CreateParams;

fn round_trip<T>(value: &T, wire: &Value)
where
    T: serde::Serialize + serde::de::DeserializeOwned + PartialEq + std::fmt::Debug,
{
    assert_eq!(&serde_json::to_value(value).unwrap(), wire, "{value:?}");
    assert_eq!(&serde_json::from_value::<T>(wire.clone()).unwrap(), value);
}

/// A thread as the host sends it, with `brief` as given: absent when `None`.
fn thread(brief: Option<Value>) -> Value {
    let mut thread = json!({"id": "0193a2f0-6c1e-7b3a-9f21-4d5e6f708192", "cwd": "/work/app",
        "title": "", "titleSource": "seed", "provider": "claude", "model": null,
        "effort": null, "fast": false, "permission": "full_access", "plan": false,
        "sessionId": null, "resumeAt": null, "filesSettledAt": null, "queueHeld": false,
        "tabOpen": true, "parent": null, "progress": null, "folders": [], "arrival": null,
        "createdAt": "2026-12-09T10:00:00.000Z", "updatedAt": "2026-12-09T10:00:00.000Z",
        "readAt": null, "seq": 0});
    if let Some(brief) = brief {
        thread["brief"] = brief;
    }
    thread
}

#[test]
fn a_thread_made_with_a_brief_keeps_it_and_one_from_before_briefs_has_none() {
    round_trip(&Brief::Environment, &json!("environment"));
    let create = |brief| CreateParams {
        cwd: "/work/app".into(),
        provider: Some("claude".into()),
        model: None,
        effort: None,
        fast: false,
        permission: None,
        plan: false,
        context_window: None,
        brief,
        additional_directories: Vec::new(),
        agent: None,
    };
    let params = |brief| {
        json!({"cwd": "/work/app", "provider": "claude", "model": null, "effort": null,
            "fast": false, "permission": null, "plan": false, "brief": brief})
    };
    round_trip(&create(Some(Brief::Environment)), &params(json!("environment")));
    round_trip(&create(None), &params(Value::Null));

    let briefed: Thread = serde_json::from_value(thread(Some(json!("environment")))).unwrap();
    assert_eq!(briefed.brief, Some(Brief::Environment));
    round_trip(&briefed, &thread(Some(json!("environment"))));
    let before: Thread = serde_json::from_value(thread(None)).unwrap();
    assert_eq!(before.brief, None);
    assert_eq!(serde_json::to_value(&before).unwrap(), thread(Some(Value::Null)));
}
