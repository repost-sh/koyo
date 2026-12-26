//! A chat's queue through the phone (`docs/chat.md` 5.3): a message sent while a turn works
//! waits at the chat's end for a turn of its own; one waiting is changed, taken off, or sent now
//! into the turn that's on; and a queue a stop holds is taken off or let go.

use koyo_agent::ids::{RunId, ThreadId};
use koyo_agent::model::{ItemBody, Run};
use koyo_agent::timeline::RowKind;
use koyo_gateway_control::DeviceId;
use koyo_phone::{Answer, QueueAct, Request, ThreadView, Update};

use super::chats::open;
use super::{TestPhone, started};

/// A chat made on `host` and opened on `phone`, by its id.
pub(super) fn opened(phone: &TestPhone, host: DeviceId, cwd: String) -> ThreadId {
    let made = phone.phone().request(Request::CreateThread { host, cwd });
    let Ok(Answer::Thread(thread)) = made else {
        panic!("a new thread was answered {made:?}");
    };
    open(phone, host, &thread.id);
    thread.id
}

/// Sends `text` to `thread` on `host` from `phone`.
pub(super) fn say(phone: &TestPhone, host: DeviceId, thread: &ThreadId, text: &str) {
    let send = Request::Send {
        host,
        thread: thread.clone(),
        text: text.to_owned(),
        files: Vec::new(),
    };
    assert_eq!(phone.phone().request(send).unwrap(), Answer::Done);
}

/// The runs waiting in `thread`'s queue, in the order of the rows that show them, which are its
/// last.
fn queued(thread: &ThreadView) -> Vec<&Run> {
    let mut waits: Vec<&Run> = (thread.rows.iter().rev())
        .map_while(|shown| match shown.row.kind {
            RowKind::Queued { run } => thread.runs.get(run),
            _ => None,
        })
        .collect();
    waits.reverse();
    waits
}

/// What the messages waiting in `thread`'s queue say, in their order.
fn waiting(thread: &ThreadView) -> Vec<&str> {
    (queued(thread).into_iter())
        .map(|run| run.prompt.text.as_str())
        .collect()
}

/// What the person said in `thread`, each message with the run it's of, in order.
fn said(thread: &ThreadView) -> Vec<(&RunId, &str)> {
    (thread.items.iter())
        .filter_map(|item| match &item.body {
            ItemBody::UserMessage(message) => Some((&item.run_id, message.text.as_str())),
            _ => None,
        })
        .collect()
}

/// Whether a run of `thread` is at work.
fn works(thread: &ThreadView) -> bool {
    thread.runs.iter().any(|run| run.status.is_live())
}

/// `thread` once its agent answered `text` in a turn of its own and nothing of it works, which
/// a message that joined another's turn never is.
pub(super) fn answered_in_turn(phone: &TestPhone, text: &str) -> ThreadView {
    let answer = format!("You said: {text}");
    phone.until("the message answered in its turn", |update| match update {
        Update::Thread { thread: view, .. }
            if !works(view) && view.items.iter().any(|item| item.body.text() == Some(&answer)) =>
        {
            Some((**view).clone())
        }
        _ => None,
    })
}

/// Does `act` to the queue of `thread` on `host` from `phone`.
fn act(phone: &TestPhone, host: DeviceId, thread: &ThreadId, act: QueueAct) {
    let asked = Request::Queue {
        host,
        thread: thread.clone(),
        act,
    };
    assert_eq!(phone.phone().request(asked).unwrap(), Answer::Done);
}

/// `thread` once what waits in its queue says `waits`, with the runs that wait.
fn until_waiting(phone: &TestPhone, waits: &[&str]) -> ThreadView {
    phone.until(&format!("the queue as {waits:?}"), |update| match update {
        Update::Thread { thread: view, .. } if waiting(view) == waits => Some((**view).clone()),
        _ => None,
    })
}

#[test]
fn a_message_sent_while_a_turn_works_waits_at_the_end_of_the_chat_for_a_turn_of_its_own() {
    let alpha = started("alpha");
    let phone = TestPhone::new();
    phone.join(&alpha);
    let host = alpha.device().unwrap();
    let thread = opened(&phone, host, alpha.root().display().to_string());

    say(&phone, host, &thread, "Show your markdown");
    say(&phone, host, &thread, "Is it on?");
    phone.until("the message waiting under the turn at work", |update| match update {
        Update::Thread { thread: view, .. } => {
            (works(view) && waiting(view) == ["Is it on?"] && view.held.is_none()).then_some(())
        }
        _ => None,
    });
    assert!(waiting(&answered_in_turn(&phone, "Is it on?")).is_empty());
}

#[test]
fn a_stop_holds_what_waits_until_the_phone_takes_it_off_or_lets_it_go() {
    let alpha = started("alpha");
    let phone = TestPhone::new();
    phone.join(&alpha);
    let host = alpha.device().unwrap();
    let thread = opened(&phone, host, alpha.root().display().to_string());
    let stopped_holding = |waits: &[&str], says: &str| {
        let stop = Request::Stop {
            host,
            thread: thread.clone(),
        };
        assert_eq!(phone.phone().request(stop).unwrap(), Answer::Done);
        phone.until("the queue held once the turn stopped", |update| match update {
            Update::Thread { thread: view, .. } if !works(view) && view.thread.queue_held => {
                assert_eq!(waiting(view), waits);
                assert_eq!(view.held.as_deref(), Some(says));
                Some(())
            }
            _ => None,
        });
    };

    say(&phone, host, &thread, "Show your markdown");
    say(&phone, host, &thread, "Not this");
    say(&phone, host, &thread, "Nor this");
    stopped_holding(&["Not this", "Nor this"], "2 queued messages are waiting");
    act(&phone, host, &thread, QueueAct::Clear);
    phone.until("the queue cleared, and held no more", |update| match update {
        Update::Thread { thread: view, .. } => {
            (waiting(view).is_empty() && !view.thread.queue_held).then_some(())
        }
        _ => None,
    });

    say(&phone, host, &thread, "Show your markdown");
    say(&phone, host, &thread, "Is it on?");
    stopped_holding(&["Is it on?"], "1 queued message is waiting");
    act(&phone, host, &thread, QueueAct::Resume);
    let view = answered_in_turn(&phone, "Is it on?");
    assert!(waiting(&view).is_empty() && !view.thread.queue_held);
    let said: Vec<_> = said(&view).into_iter().map(|(_, says)| says).collect();
    assert_eq!(said, ["Show your markdown", "Show your markdown", "Is it on?"]);
}

#[test]
fn a_waiting_message_is_changed_taken_off_or_sent_now_into_the_turn_at_work() {
    let alpha = started("alpha");
    let phone = TestPhone::new();
    phone.join(&alpha);
    let host = alpha.device().unwrap();
    let thread = opened(&phone, host, alpha.root().display().to_string());

    say(&phone, host, &thread, "Stream 10 tokens a second for 60 seconds");
    say(&phone, host, &thread, "First");
    say(&phone, host, &thread, "Second");
    let view = until_waiting(&phone, &["First", "Second"]);
    let [first, second] = queued(&view)[..] else {
        panic!("the queue was {:?}", waiting(&view));
    };
    let (first, second) = (first.id.clone(), second.id.clone());

    let edit = QueueAct::Edit {
        run: first.clone(),
        text: "First, changed".to_owned(),
    };
    act(&phone, host, &thread, edit);
    until_waiting(&phone, &["First, changed", "Second"]);
    act(&phone, host, &thread, QueueAct::Remove { run: second });
    until_waiting(&phone, &["First, changed"]);

    act(&phone, host, &thread, QueueAct::SendNow { run: first });
    let view = until_waiting(&phone, &[]);
    let [(turn, _), (joined, "First, changed")] = said(&view)[..] else {
        panic!("the chat's messages were {:?}", said(&view));
    };
    assert_eq!(turn, joined, "the message got a turn of its own");
    assert!(works(&view));
}
