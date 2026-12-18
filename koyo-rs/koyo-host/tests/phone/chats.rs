//! A host's chats through the phone (`docs/chat.md` 5): a thread made, opened and followed
//! row by row as the agent answers, its answer streaming in as only its text, a message sent
//! with a file larger than two of the pieces it goes up in (`docs/remote.md` 6.4), a chat set
//! to a model, an effort and a mode its agent offers, a message sent while a turn works waiting
//! in the queue for its own, a queue a stop holds until the phone lets it go, what goes on in a
//! chat said in the hosts' lists until a person has seen it, and a chat closed on one phone told
//! to another that has it open (D13).

use std::cell::RefCell;
use std::path::{Path, PathBuf};

use koyo_agent::activity::{Activity, Attention};
use koyo_agent::ids::ThreadId;
use koyo_agent::methods::UpdateParams;
use koyo_agent::model::{Effort, Item, ItemBody, Mode, UserMessage};
use koyo_agent::timeline::RowKind;
use koyo_agent::ATTACHMENT_PIECE_BYTES;
use koyo_gateway_control::DeviceId;
use koyo_phone::{Answer, FileToSend, Request, ThreadView, Update};

use super::{TestPhone, started};

/// A file of `len` bytes, each byte its offset's remainder by 251.
fn file_of(path: &Path, len: usize) {
    let bytes: Vec<u8> = (0..len).map(|at| (at % 251) as u8).collect();
    std::fs::write(path, bytes).unwrap();
}

/// The file the host keeps called `file`, somewhere under `root`.
fn kept(root: &Path, file: &str) -> Option<PathBuf> {
    let mut folders = vec![root.to_owned()];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(&folder).ok()?.flatten() {
            let path = entry.path();
            if path.is_dir() {
                folders.push(path);
            } else if path.file_name().is_some_and(|name| name == file) {
                return Some(path);
            }
        }
    }
    None
}

/// The person's message in `thread`, once it's there.
fn said(thread: &ThreadView) -> Option<&UserMessage> {
    thread.items.iter().find_map(|item| match &item.body {
        ItemBody::UserMessage(message) => Some(message),
        _ => None,
    })
}

/// The agent's answer in `thread`, once it's there.
fn answered(thread: &ThreadView) -> Option<&str> {
    thread.items.iter().find_map(|item| match &item.body {
        ItemBody::AssistantText(text) => Some(text.text.as_str()),
        _ => None,
    })
}

/// Opens `thread` on `host` on `phone`, answered done, and the thread as it opens, which comes
/// as an update.
fn open(phone: &TestPhone, host: DeviceId, thread: &ThreadId) -> ThreadView {
    let open = Request::OpenThread {
        host,
        thread: thread.clone(),
    };
    assert_eq!(phone.phone().request(open).unwrap(), Answer::Done);
    phone.until("the thread as it opens", |update| match update {
        Update::Thread { thread: view, .. } if view.id == *thread => Some((**view).clone()),
        _ => None,
    })
}

/// A chat made on `host` and opened on `phone`, by its id.
fn opened(phone: &TestPhone, host: DeviceId, cwd: String) -> ThreadId {
    let made = phone.phone().request(Request::CreateThread { host, cwd });
    let Ok(Answer::Thread(thread)) = made else {
        panic!("a new thread was answered {made:?}");
    };
    open(phone, host, &thread.id);
    thread.id
}

/// Sends `text` to `thread` on `host` from `phone`.
fn say(phone: &TestPhone, host: DeviceId, thread: &ThreadId, text: &str) {
    let send = Request::Send {
        host,
        thread: thread.clone(),
        text: text.to_owned(),
        files: Vec::new(),
    };
    assert_eq!(phone.phone().request(send).unwrap(), Answer::Done);
}

/// What the messages waiting in `thread`'s queue say, in the order of the rows that show them,
/// which are its last.
fn waiting(thread: &ThreadView) -> Vec<&str> {
    let mut waits: Vec<&str> = (thread.rows.iter().rev())
        .map_while(|shown| match shown.row.kind {
            RowKind::Queued { run } => thread.runs.get(run),
            _ => None,
        })
        .map(|run| run.prompt.text.as_str())
        .collect();
    waits.reverse();
    waits
}

/// Whether a run of `thread` is at work.
fn works(thread: &ThreadView) -> bool {
    thread.runs.iter().any(|run| run.status.is_live())
}

/// `thread` once its agent answered `text` in a turn of its own and nothing of it works, which
/// a message that joined another's turn never is.
fn answered_in_turn(phone: &TestPhone, text: &str) -> ThreadView {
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

/// The text of each of `items` text streams into, in order.
fn streamed(items: &[Item]) -> Vec<&str> {
    items.iter().filter_map(|item| item.body.text()).collect()
}

#[test]
fn a_phone_chats_with_a_hosts_agent_and_sends_a_large_file() {
    let alpha = started("alpha");
    let phone = TestPhone::new();
    phone.join(&alpha);
    let host = alpha.device().unwrap();
    let cwd = alpha.root().display().to_string();
    let made = phone
        .phone()
        .request(Request::CreateThread { host, cwd })
        .unwrap();
    let Answer::Thread(thread) = made else {
        panic!("a new thread was answered {made:?}");
    };
    assert_eq!(thread.provider, "fake");
    let view = open(&phone, host, &thread.id);
    assert!(view.items.is_empty() && view.rows.is_empty());

    let big = phone.root.join("big.bin");
    let len = 9 << 20;
    assert!(len > 2 * ATTACHMENT_PIECE_BYTES);
    file_of(&big, len);
    let send = Request::Send {
        host,
        thread: thread.id.clone(),
        text: "Is it on?".to_owned(),
        files: vec![FileToSend {
            path: big.clone(),
            name: "big.bin".to_owned(),
            mime: "application/octet-stream".to_owned(),
        }],
    };
    assert_eq!(phone.phone().request(send).unwrap(), Answer::Done);
    let view = phone.until("the agent's whole answer, in rows", |update| match update {
        Update::Thread { thread: view, .. }
            if answered(view) == Some("You said: Is it on?") && !view.rows.is_empty() =>
        {
            Some(view.clone())
        }
        _ => None,
    });
    let message = said(&view).unwrap();
    assert_eq!(message.text, "Is it on?");
    let [attachment] = &message.attachments[..] else {
        panic!("the message came with {:?}", message.attachments);
    };
    assert_eq!(attachment.name, "big.bin");
    let on_host = kept(&alpha.data(), &attachment.file)
        .unwrap_or_else(|| panic!("the host keeps no {}", attachment.file));
    assert_eq!(std::fs::read(on_host).unwrap(), std::fs::read(big).unwrap());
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
    let clear = Request::ClearQueue {
        host,
        thread: thread.clone(),
    };
    assert_eq!(phone.phone().request(clear).unwrap(), Answer::Done);
    phone.until("the queue cleared, and held no more", |update| match update {
        Update::Thread { thread: view, .. } => {
            (waiting(view).is_empty() && !view.thread.queue_held).then_some(())
        }
        _ => None,
    });

    say(&phone, host, &thread, "Show your markdown");
    say(&phone, host, &thread, "Is it on?");
    stopped_holding(&["Is it on?"], "1 queued message is waiting");
    let resume = Request::ResumeQueue {
        host,
        thread: thread.clone(),
    };
    assert_eq!(phone.phone().request(resume).unwrap(), Answer::Done);
    let view = answered_in_turn(&phone, "Is it on?");
    assert!(waiting(&view).is_empty() && !view.thread.queue_held);
    let said: Vec<_> = (view.items.iter())
        .filter_map(|item| match &item.body {
            ItemBody::UserMessage(message) => Some(message.text.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(said, ["Show your markdown", "Show your markdown", "Is it on?"]);
}

#[test]
fn a_chat_left_working_in_the_background_is_unread_on_every_phone_until_one_has_seen_it() {
    let alpha = started("alpha");
    let (first, second) = (TestPhone::new(), TestPhone::new());
    first.join(&alpha);
    second.join(&alpha);
    let host = alpha.device().unwrap();
    let cwd = alpha.root().display().to_string();
    let made = first
        .phone()
        .request(Request::CreateThread { host, cwd })
        .unwrap();
    let Answer::Thread(thread) = made else {
        panic!("a new thread was answered {made:?}");
    };
    for phone in [&first, &second] {
        let listed = phone.phone().request(Request::Threads { host });
        assert!(matches!(listed, Ok(Answer::Threads(_))), "{listed:?}");
    }
    open(&first, host, &thread.id);
    let says = |phone: &TestPhone, what: &str, attention: Option<Attention>| -> Activity {
        phone.until(what, |update| match update {
            Update::Threads { threads, .. } => (threads.iter())
                .find(|listed| listed.summary.id == thread.id)
                .map(|listed| listed.activity)
                .filter(|says| says.work.beside.tasks == 1 && !says.work.turn)
                .filter(|says| says.attention == attention),
            _ => None,
        })
    };

    let send = Request::Send {
        host,
        thread: thread.id.clone(),
        text: "Keep working in the background".to_owned(),
        files: Vec::new(),
    };
    assert_eq!(first.phone().request(send).unwrap(), Answer::Done);
    for phone in [&first, &second] {
        says(phone, "the chat unread, its task running", Some(Attention::Unread));
    }
    first.until("the open chat at work beside its turn", |update| match update {
        Update::Thread { thread: view, .. } => {
            (view.work.beside.tasks == 1 && !view.work.turn).then_some(())
        }
        _ => None,
    });

    let read = Request::ReadThread {
        host,
        thread: thread.id.clone(),
    };
    assert_eq!(first.phone().request(read).unwrap(), Answer::Done);
    for phone in [&first, &second] {
        says(phone, "the chat seen, its task still running", None);
    }
}

#[test]
fn an_answer_streams_in_as_only_its_text_and_the_thread_after_holds_it() {
    let alpha = started("alpha");
    let phone = TestPhone::new();
    phone.join(&alpha);
    let host = alpha.device().unwrap();
    let cwd = alpha.root().display().to_string();
    let made = phone
        .phone()
        .request(Request::CreateThread { host, cwd })
        .unwrap();
    let Answer::Thread(thread) = made else {
        panic!("a new thread was answered {made:?}");
    };
    let shown = RefCell::new(open(&phone, host, &thread.id));
    let send = Request::Send {
        host,
        thread: thread.id.clone(),
        text: "Is it on?".to_owned(),
        files: Vec::new(),
    };
    assert_eq!(phone.phone().request(send).unwrap(), Answer::Done);
    let take = |update: &Update| match update {
        Update::Thread { thread: view, .. } => *shown.borrow_mut() = (**view).clone(),
        Update::ThreadAppended {
            thread: grown,
            item,
            text,
            ..
        } => {
            assert_eq!(*grown, thread.id);
            let mut view = shown.borrow_mut();
            let held = (view.items.iter_mut().rev()).find(|held| held.id == *item);
            let streams = held.and_then(|held| held.body.text_mut()).unwrap();
            streams.push_str(text);
        }
        _ => {}
    };
    phone.until("the answer grown whole by its text alone", |update| {
        take(update);
        let grown = matches!(update, Update::ThreadAppended { .. });
        (grown && answered(&shown.borrow()) == Some("You said: Is it on?")).then_some(())
    });
    let built: Vec<String> = (streamed(&shown.borrow().items).into_iter())
        .map(str::to_owned)
        .collect();
    let settled = phone.until("the turn settled", |update| match update {
        Update::Thread { thread: view, .. } if view.runs.iter().all(|run| !run.status.is_live()) => {
            Some((**view).clone())
        }
        _ => None,
    });
    assert_eq!(streamed(&settled.items), built);
}

#[test]
fn a_phone_sets_a_chat_to_a_model_effort_and_mode_its_agent_offers() {
    let alpha = started("alpha");
    let phone = TestPhone::new();
    phone.join(&alpha);
    let host = alpha.device().unwrap();
    let cwd = alpha.root().display().to_string();
    let made = phone.phone().request(Request::CreateThread {
        host,
        cwd: cwd.clone(),
    });
    let Ok(Answer::Thread(thread)) = made else {
        panic!("a new thread was answered {made:?}");
    };
    let asked = Request::Catalog {
        host,
        cwd,
        provider: Some(thread.provider.clone()),
    };
    let offered = phone.phone().request(asked);
    let Ok(Answer::Catalog(catalog)) = offered else {
        panic!("the agent's catalog was answered {offered:?}");
    };
    let quick = catalog.models.iter().find(|model| !model.auto).unwrap();
    let open = Request::OpenThread {
        host,
        thread: thread.id.clone(),
    };
    phone.phone().request(open).unwrap();

    let params = UpdateParams {
        model: Some(Some(quick.id.clone())),
        effort: Some(Some(Effort::High)),
        permission: Some(Some(Mode::FullAccess)),
        ..UpdateParams::of(thread.id.clone())
    };
    let set = phone
        .phone()
        .request(Request::UpdateThread { host, params });
    let Ok(Answer::Thread(set)) = set else {
        panic!("setting the chat was answered {set:?}");
    };
    let chosen = (Some(quick.id.clone()), Some(Effort::High), Some(Mode::FullAccess));
    assert_eq!((set.model, set.effort, set.permission), chosen);
    phone.until("the open chat handed on as it was set", |update| match update {
        Update::Thread { thread: view, .. }
            if (view.thread.model.clone(), view.thread.effort, view.thread.permission)
                == chosen =>
        {
            Some(())
        }
        _ => None,
    });
}

#[test]
fn a_chat_closed_on_one_phone_says_so_to_another_that_has_it_open() {
    let alpha = started("alpha");
    let first = TestPhone::new();
    first.join(&alpha);
    let second = TestPhone::new();
    second.join(&alpha);
    let host = alpha.device().unwrap();
    let cwd = alpha.root().display().to_string();
    let made = first
        .phone()
        .request(Request::CreateThread { host, cwd })
        .unwrap();
    let Answer::Thread(thread) = made else {
        panic!("a new thread was answered {made:?}");
    };
    for phone in [&first, &second] {
        assert!(open(phone, host, &thread.id).thread.tab_open);
    }

    let close = Request::CloseThread {
        host,
        thread: thread.id.clone(),
    };
    assert_eq!(first.phone().request(close).unwrap(), Answer::Done);
    second.until(
        "the second phone told the chat closed",
        |update| match update {
            Update::Thread { thread: view, .. }
                if view.id == thread.id && !view.thread.tab_open =>
            {
                Some(())
            }
            _ => None,
        },
    );
}
