//! The home through the phone (`phone_host fixtures`): a chat and a terminal made in the main
//! checkout of the host's project, and the home once it lists them, the Mac's app not running, so
//! each worktree's sessions stand alone and the projects are in the one space of every project.

use std::path::Path;

use koyo_agent::model::Thread;
use koyo_gateway_control::DeviceId;
use koyo_phone::ffi::outcome;
use koyo_phone::{Answer, Home, Request, Update};
use koyo_term_control::TerminalRecord;

use super::{Recorder, put};
use crate::homes;
use crate::host::Failed;

/// A chat and a terminal made in `project` on `host`, and the home that lists both: the chat and
/// the terminal, as they were made, and the home.
pub fn capture(
    phone: &Recorder,
    out: &Path,
    host: DeviceId,
    project: &Path,
) -> Result<(Thread, TerminalRecord, Home), Failed> {
    let made = phone.ask(Request::CreateThread {
        host,
        cwd: project.display().to_string(),
    });
    put(out, "answer-thread.json", outcome(&made).into_bytes())?;
    let Ok(Answer::Thread(thread)) = made else {
        return Err(format!("a new chat was answered {made:?}").into());
    };
    let opened = phone.ask(Request::OpenTerminal {
        host,
        worktree: project.to_owned(),
    });
    put(out, "answer-terminal.json", outcome(&opened).into_bytes())?;
    let Ok(Answer::Terminal(record)) = opened else {
        return Err(format!("a new terminal was answered {opened:?}").into());
    };
    let home = phone.until("the home with the chat and the terminal", |update| {
        let home = homes::of(update)?;
        homes::at(home, project)?;
        let sessions = homes::sessions(home);
        let chat = sessions.iter().any(|(session, _)| homes::is_chat(session, &thread.id.0));
        let terminal = (sessions.iter())
            .any(|(session, _)| homes::is_terminal(session, &record.handle.0));
        (chat && terminal).then(|| update.clone())
    })?;
    put(out, "update-home.json", serde_json::to_vec(&home)?)?;
    let Update::Home(home) = home else {
        return Err("the home came as another update".into());
    };
    Ok((*thread, *record, *home))
}
