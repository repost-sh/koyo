//! What a person hasn't read of a chat through the phone (`docs/chat.md` 5.3): marked as they come back
//! to it, from when any device of theirs last had it read, until they answer.

use koyo_agent::timeline::RowKind;
use koyo_phone::{Answer, Request, ThreadView, Update};

use super::queue::{answered_in_turn, opened, say};
use super::{TestPhone, started};

/// Where the answers the person hasn't read start in `thread`: the answer under the line that says so,
/// and how many it counts.
fn unread(thread: &ThreadView) -> Option<(&str, usize)> {
    let at = (thread.rows.iter()).position(|shown| matches!(shown.row.kind, RowKind::Unread { .. }))?;
    let (RowKind::Unread { count }, RowKind::Answer { item, .. }) =
        (&thread.rows.get(at)?.row.kind, &thread.rows.get(at + 1)?.row.kind)
    else {
        return None;
    };
    Some((thread.items.get(*item)?.body.text()?, *count))
}

#[test]
fn a_person_back_at_a_chat_sees_where_what_no_device_read_starts_until_they_answer() {
    let alpha = started("alpha");
    let (phone, other) = (TestPhone::new(), TestPhone::new());
    phone.join(&alpha);
    other.join(&alpha);
    let host = alpha.device().unwrap();
    let cwd = alpha.root().display().to_string();
    let thread = opened(&phone, host, cwd);
    let say = |text: &str| {
        say(&phone, host, &thread, text);
        answered_in_turn(&phone, text)
    };
    let come_back = |on: &TestPhone| {
        let read = Request::ReadThread {
            host,
            thread: thread.clone(),
            back: true,
        };
        assert_eq!(on.phone().request(read).unwrap(), Answer::Done);
    };

    say("One");
    come_back(&other);
    assert_eq!(unread(&say("Two")), None, "not back on this phone yet");
    come_back(&phone);
    phone.until("the line over what no device had read", |update| match update {
        Update::Thread { thread: view, .. } => {
            (unread(view) == Some(("You said: Two", 1))).then_some(())
        }
        _ => None,
    });
    assert_eq!(unread(&say("Three")), None, "the person answered");
}
