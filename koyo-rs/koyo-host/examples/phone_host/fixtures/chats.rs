//! A chat through the phone (`phone_host fixtures`): made, listed, opened, set to a model, an
//! effort and a mode its agent offers, said something to, its answer streaming in, and shown
//! work, its work laid out quietly, asked for a plan, said something to while a turn works,
//! which a stop holds in its queue, then closed.

use std::path::Path;

use koyo_agent::ids::ThreadId;
use koyo_agent::methods::UpdateParams;
use koyo_agent::model::Mode;
use koyo_agent::timeline::RowKind;
use koyo_agent::verbosity::Preset;
use koyo_gateway_control::DeviceId;
use koyo_phone::ffi::outcome;
use koyo_phone::{Answer, Request, Update};

use super::{Recorder, put};
use crate::host::Failed;

/// A chat made, listed, opened, set to a model, an effort and a mode its agent offers, said
/// something to, its answer streaming in, and shown work, its work laid out quietly, asked for a
/// plan, said something to while a turn works, which a stop holds in its queue, then closed.
pub fn capture(phone: &Recorder, out: &Path, host: DeviceId, project: &Path) -> Result<(), Failed> {
    let cwd = project.display().to_string();
    let made = phone.ask(Request::CreateThread {
        host,
        cwd: cwd.clone(),
    });
    put(out, "answer-thread.json", outcome(&made).into_bytes())?;
    let Ok(Answer::Thread(thread)) = made else {
        return Err(format!("a new chat was answered {made:?}").into());
    };
    let (thread, provider) = (thread.id, thread.provider);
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
    let opened = phone.until("the chat as it opens", |update| match update {
        Update::Thread { thread: view, .. } if view.id == thread => Some(update.clone()),
        _ => None,
    })?;
    put(out, "update-thread-opened.json", serde_json::to_vec(&opened)?)?;
    set(phone, out, (host, &thread), cwd, provider)?;
    said(phone, out, (host, &thread))?;
    quiet(phone, out, &thread)?;
    planned(phone, out, (host, &thread))?;
    held(phone, out, (host, &thread))?;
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
            if threads.iter().all(|listed| !listed.summary.tab_open))
        .then(|| update.clone())
    })?;
    put(out, "update-threads.json", serde_json::to_vec(&followed)?)
}

/// `thread` on `host` said something to, its answer streaming in, and asked to show its work,
/// each answer kept once the turn that gave it is settled.
fn said(phone: &Recorder, out: &Path, (host, thread): (DeviceId, &ThreadId)) -> Result<(), Failed> {
    for (text, name, streamed) in [
        (
            "Is it on?",
            "update-thread-said.json",
            Some("update-thread-appended.json"),
        ),
        ("Show your work, please", "update-thread-work.json", None),
    ] {
        let send = Request::Send {
            host,
            thread: thread.clone(),
            text: text.to_owned(),
            files: Vec::new(),
        };
        phone.ask(send)?;
        if let Some(streamed) = streamed {
            let grown = phone.until("the answer streaming in", |update| {
                matches!(update, Update::ThreadAppended { .. }).then(|| update.clone())
            })?;
            put(out, streamed, serde_json::to_vec(&grown)?)?;
        }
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
    Ok(())
}

/// `thread`, open with its work shown, laid out again at the Mac's Quiet verbosity, which
/// folds a settled turn's work behind one line; then back at the default.
fn quiet(phone: &Recorder, out: &Path, thread: &ThreadId) -> Result<(), Failed> {
    let laid_out = |preset| Request::ChatVerbosity { preset };
    phone.ask(laid_out(Preset::Quiet))?;
    let folded = phone.until("the chat laid out again", |update| match update {
        Update::Thread { thread: view, .. }
            if view.id == *thread
                && (view.rows.iter())
                    .any(|shown| matches!(shown.row.kind, RowKind::Fold { .. })) =>
        {
            Some(update.clone())
        }
        _ => None,
    })?;
    put(out, "update-thread-quiet.json", serde_json::to_vec(&folded)?)?;
    phone.ask(laid_out(Preset::Normal))?;
    Ok(())
}

/// `thread` on `host` asked for a plan of its task, kept once its agent stopped partway, a step of
/// it still running.
fn planned(phone: &Recorder, out: &Path, (host, thread): (DeviceId, &ThreadId)) -> Result<(), Failed> {
    phone.ask(Request::Send {
        host,
        thread: thread.clone(),
        text: "Show your plan, then stop".to_owned(),
        files: Vec::new(),
    })?;
    let stopped = phone.until("the plan stopped partway", |update| match update {
        Update::Thread { thread: view, .. }
            if view.id == *thread
                && view.thread.progress.is_some()
                && view.runs.iter().all(|run| !run.status.is_live()) =>
        {
            Some(update.clone())
        }
        _ => None,
    })?;
    put(out, "update-thread-plan.json", serde_json::to_vec(&stopped)?)
}

/// `thread` on `host` said something to while a turn of it works, which waits in its queue, and
/// the turn stopped, which holds the queue for a person: kept as it is then.
fn held(phone: &Recorder, out: &Path, (host, thread): (DeviceId, &ThreadId)) -> Result<(), Failed> {
    for text in ["Show your markdown", "And the tests?"] {
        phone.ask(Request::Send {
            host,
            thread: thread.clone(),
            text: text.to_owned(),
            files: Vec::new(),
        })?;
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
    let held = phone.until("the queue held once the turn stopped", |update| match update {
        Update::Thread { thread: view, .. }
            if view.id == *thread
                && view.thread.queue_held
                && view.runs.iter().all(|run| !run.status.is_live()) =>
        {
            Some(update.clone())
        }
        _ => None,
    })?;
    put(out, "update-thread-held.json", serde_json::to_vec(&held)?)
}

/// `thread` on `host`, working in `cwd`, set as the composer's chips set it, from what its
/// agent, `provider`, offers: the model that can't run in Auto, the most effort it has, and
/// Accept edits.
fn set(
    phone: &Recorder,
    out: &Path,
    (host, thread): (DeviceId, &ThreadId),
    cwd: String,
    provider: String,
) -> Result<(), Failed> {
    let asked = Request::Catalog {
        host,
        cwd,
        provider: Some(provider),
    };
    let offered = phone.ask(asked);
    put(out, "answer-catalog.json", outcome(&offered).into_bytes())?;
    let Ok(Answer::Catalog(catalog)) = offered else {
        return Err(format!("the agent's catalog was answered {offered:?}").into());
    };
    let quick = (catalog.models.iter())
        .find(|model| !model.auto)
        .ok_or("the agent offers no model that can't run in Auto")?;
    let params = UpdateParams {
        model: Some(Some(quick.id.clone())),
        effort: Some(quick.efforts.last().copied()),
        permission: Some(Some(Mode::AcceptEdits)),
        ..UpdateParams::of(thread.clone())
    };
    let changed = phone.ask(Request::UpdateThread { host, params });
    put(out, "answer-updated.json", outcome(&changed).into_bytes())
}
