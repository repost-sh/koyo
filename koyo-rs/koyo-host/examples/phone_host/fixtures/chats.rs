//! A chat through the phone (`phone_host fixtures`): made, listed, opened, said something to and
//! shown work, then stopped and closed.

use std::path::Path;

use koyo_gateway_control::DeviceId;
use koyo_phone::ffi::outcome;
use koyo_phone::{Answer, Request, Update};

use super::{Recorder, put};
use crate::host::Failed;

/// A chat made, listed, opened, said something to and shown work, then stopped and closed.
pub fn capture(phone: &Recorder, out: &Path, host: DeviceId, project: &Path) -> Result<(), Failed> {
    let cwd = project.display().to_string();
    let made = phone.ask(Request::CreateThread { host, cwd });
    put(out, "answer-thread.json", outcome(&made).into_bytes())?;
    let Ok(Answer::Thread(thread)) = made else {
        return Err(format!("a new chat was answered {made:?}").into());
    };
    let thread = thread.id;
    put(
        out,
        "answer-threads.json",
        outcome(&phone.ask(Request::Threads { host })).into_bytes(),
    )?;
    let open = Request::OpenThread {
        host,
        thread: thread.clone(),
    };
    put(
        out,
        "answer-opened.json",
        outcome(&phone.ask(open)).into_bytes(),
    )?;
    for (text, name) in [
        ("Is it on?", "update-thread-said.json"),
        ("Show your work, please", "update-thread-work.json"),
    ] {
        let send = Request::Send {
            host,
            thread: thread.clone(),
            text: text.to_owned(),
            files: Vec::new(),
        };
        phone.ask(send)?;
        let said = format!("You said: {text}");
        let answered = phone.until("the agent's answer", |update| match update {
            Update::Thread { thread: view, .. }
                if view
                    .items
                    .iter()
                    .any(|item| item.body.text() == Some(&said))
                    && view.runs.iter().all(|run| !run.status.is_live()) =>
            {
                Some(update.clone())
            }
            _ => None,
        })?;
        put(out, name, serde_json::to_vec(&answered)?)?;
    }
    let stop = Request::Stop {
        host,
        thread: thread.clone(),
    };
    put(
        out,
        "answer-stopped.json",
        outcome(&phone.ask(stop)).into_bytes(),
    )?;
    put(
        out,
        "answer-left.json",
        outcome(&phone.ask(Request::LeaveThread {
            host,
            thread: thread.clone(),
        }))
        .into_bytes(),
    )?;
    put(
        out,
        "answer-closed.json",
        outcome(&phone.ask(Request::CloseThread { host, thread })).into_bytes(),
    )?;
    put(
        out,
        "answer-threads-closed.json",
        outcome(&phone.ask(Request::Threads { host })).into_bytes(),
    )?;
    let followed = phone.until("the chats' list without the one closed", |update| {
        matches!(update, Update::Threads { threads, .. }
            if threads.iter().all(|listed| !listed.tab_open))
        .then(|| update.clone())
    })?;
    put(out, "update-threads.json", serde_json::to_vec(&followed)?)
}
