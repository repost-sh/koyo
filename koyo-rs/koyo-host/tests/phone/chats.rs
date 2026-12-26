//! A host's chats through the phone (`docs/chat.md` 5): a thread made, opened and followed
//! row by row as the agent answers, its answer streaming in as only its text, a message sent
//! with a file larger than two of the pieces it goes up in (`docs/remote.md` 6.4), a chat set
//! to a model, an effort and a mode its agent offers, what goes on in a chat said in the home
//! until a person has seen it, and a chat closed on one phone told to another that has it open
//! (D13).

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};

use koyo_agent::ATTACHMENT_PIECE_BYTES;
use koyo_agent::activity::{Activity, Attention};
use koyo_agent::ids::ThreadId;
use koyo_agent::kept::Rendition;
use koyo_agent::methods::UpdateParams;
use koyo_agent::model::{Effort, Item, ItemBody, Mode, UserMessage};
use koyo_agent::pictures;
use koyo_gateway_control::DeviceId;
use koyo_phone::{Answer, FileToSend, HomeSession, Request, ThreadView, Update};

use super::queue::{opened, say};
use super::{TestPhone, homes, started};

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
pub(super) fn open(phone: &TestPhone, host: DeviceId, thread: &ThreadId) -> ThreadView {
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
            on_host: None,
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
fn a_picture_an_agents_tool_gave_back_is_read_from_the_host_once_and_kept() {
    let alpha = started("alpha");
    let phone = TestPhone::new();
    phone.join(&alpha);
    let host = alpha.device().unwrap();
    let cwd = alpha.root().display().to_string();
    let thread = opened(&phone, host, cwd);
    say(&phone, host, &thread, "Show your pictures");
    let given = phone.until(
        "the pictures the agent's tools gave back",
        |update| match update {
            Update::Thread { thread: view, .. } => {
                let given: Vec<_> = view.items.iter().flat_map(pictures::of).cloned().collect();
                (given.len() == 3).then_some(given)
            }
            _ => None,
        },
    );
    let listed = phone.phone().request(Request::ThreadPictures {
        host,
        thread: thread.clone(),
    });
    assert_eq!(listed, Ok(Answer::Pictures(given.clone())));
    let folder = phone.root.join("pictures");
    let read = |file: &str, rendition: Rendition| {
        phone.phone().request(Request::ReadFile {
            host,
            file: file.to_owned(),
            rendition,
            folder: folder.clone(),
        })
    };
    let file = &given[0].file;
    let path = folder.join(file);
    assert_eq!(read(file, Rendition::Whole), Ok(Answer::File(path.clone())));
    let on_host = kept(&alpha.data(), file).unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), std::fs::read(&on_host).unwrap());

    let small = phone.phone().request(Request::ReadThumbnails {
        host,
        files: (given.iter().map(|picture| picture.file.clone()))
            .chain(["gone.png".to_owned()])
            .collect(),
        folder: folder.clone(),
    });
    let Ok(Answer::Thumbnails(small)) = small else {
        panic!("the thumbnails were answered {small:?}");
    };
    assert_eq!(small.len(), given.len(), "one of each, and none the host hasn't");
    for path in small.values() {
        assert!(std::fs::read(path).unwrap().starts_with(b"RIFF"), "a light copy is a WebP");
    }

    let reply = Request::Send {
        host,
        thread: thread.clone(),
        text: "Make this one blue".to_owned(),
        files: vec![FileToSend {
            path: folder.join("not here.png"),
            name: given[0].name.clone(),
            mime: given[0].mime.clone(),
            on_host: Some(file.clone()),
        }],
    };
    assert_eq!(phone.phone().request(reply).unwrap(), Answer::Done);
    phone.until(
        "the reply with the picture it's to",
        |update| match update {
            Update::Thread { thread: view, .. } => {
                view.items.iter().find_map(|item| match &item.body {
                    ItemBody::UserMessage(UserMessage {
                        text, attachments, ..
                    }) if text == "Make this one blue" => {
                        (attachments.len() == 1 && attachments[0].file == *file).then_some(())
                    }
                    _ => None,
                })
            }
            _ => None,
        },
    );
    let Ok(Answer::Pictures(again)) = phone.phone().request(Request::ThreadPictures {
        host,
        thread,
    }) else {
        panic!("the pictures couldn't be listed");
    };
    assert_eq!(again, given, "a picture sent again is listed once");

    std::fs::remove_file(on_host).unwrap();
    assert_eq!(read(file, Rendition::Whole), Ok(Answer::File(path)), "it's here already");
    assert!(read("../outside.png", Rendition::Whole).is_err(), "a file outside the folder");
}

#[test]
fn a_picture_an_agents_answer_shows_comes_with_the_answer() {
    let alpha = started("alpha");
    let phone = TestPhone::new();
    phone.join(&alpha);
    let host = alpha.device().unwrap();
    let cwd = alpha.root().display().to_string();
    let thread = opened(&phone, host, cwd);
    say(&phone, host, &thread, "Draw me a picture");
    let (said, shown) = phone.until("the answer with its picture", |update| match update {
        Update::Thread { thread: view, .. } => {
            view.items.iter().find_map(|item| match &item.body {
                ItemBody::AssistantText(answer) if !answer.images.is_empty() => {
                    Some((answer.text.clone(), answer.images.clone()))
                }
                _ => None,
            })
        }
        _ => None,
    });
    let [picture] = &shown[..] else {
        panic!("the answer shows {shown:?}");
    };
    let source = &picture.sources[0];
    assert!(said.contains(&format!("]({source})")), "{source} in {said:?}");
}

#[test]
fn a_chat_left_working_in_the_background_is_unread_on_every_phone_until_one_has_seen_it() {
    let alpha = started("alpha");
    let (first, second) = (TestPhone::new(), TestPhone::new());
    first.join(&alpha);
    second.join(&alpha);
    let host = alpha.device().unwrap();
    let cwd = alpha.project("koyo").unwrap().display().to_string();
    let made = first
        .phone()
        .request(Request::CreateThread { host, cwd })
        .unwrap();
    let Answer::Thread(thread) = made else {
        panic!("a new thread was answered {made:?}");
    };
    for phone in [&first, &second] {
        assert_eq!(phone.phone().request(Request::Home { host }), Ok(Answer::Done));
    }
    open(&first, host, &thread.id);
    let listed = |update: &Update, attention: Option<Attention>| -> Option<Activity> {
        let sessions = homes::sessions(homes::of(update)?);
        let chat = (sessions.into_iter()).find_map(|(session, _)| match session {
            HomeSession::Chat { thread: listed, .. } if listed.summary.id == thread.id => {
                Some(listed.activity)
            }
            _ => None,
        });
        chat.filter(|says| says.work.beside.tasks == 1 && !says.work.turn)
            .filter(|says| says.attention == attention)
    };
    let says = |phone: &TestPhone, what: &str, attention: Option<Attention>| -> Activity {
        phone.until(what, |update| listed(update, attention))
    };

    let send = Request::Send {
        host,
        thread: thread.id.clone(),
        text: "Keep working in the background".to_owned(),
        files: Vec::new(),
    };
    assert_eq!(first.phone().request(send).unwrap(), Answer::Done);
    says(&second, "the chat unread, its task running", Some(Attention::Unread));
    let unread = Cell::new(false);
    let at_work = Cell::new(false);
    first.until(
        "the chat unread, its task running, and the open chat at work beside its turn",
        |update| {
            if listed(update, Some(Attention::Unread)).is_some() {
                unread.set(true);
            }
            if let Update::Thread { thread: view, .. } = update
                && view.work.beside.tasks == 1
                && !view.work.turn
            {
                at_work.set(true);
            }
            (unread.get() && at_work.get()).then_some(())
        },
    );

    let read = Request::ReadThread {
        host,
        thread: thread.id.clone(),
        back: false,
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
