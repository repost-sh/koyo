//! `--visual-check-chat-details`: the details card in the window's right sidebar with what the
//! phone's own pictures of a tab's info show, saved as PNGs under `.artifacts/qa/chat-details/`
//! to hold beside them (`koyo-swift/Screens/antigravity-info-*.png`,
//! `antigravity-orchestrator-*.png`): a chat coordinating a swarm, with an artifact, subagents, its
//! agent and a folder besides its own; and an
//! orchestrator's, with its plan; light and dark, and as narrow as the sidebar goes. The fake
//! provider answers the chat, and the card's given the rest here.
//!
//! ```sh
//! mkdir -p .artifacts/c/tmp &&
//!   KOYO_AGENT_PROVIDER=fake KOYO_DATA_DIR=$PWD/.artifacts/c TMPDIR=$PWD/.artifacts/c/tmp \
//!   KOYO_CONFIG_DIR=$PWD/.artifacts/qa/chat-details/config KOYO_LOG_DIR=$PWD/.artifacts/c/logs \
//!   script/cargo run -p koyo --features visual-check -- --visual-check-chat-details
//! ```

use std::path::PathBuf;
use std::time::Duration;

use chrono::{SecondsFormat, TimeDelta, Utc};
use gpui_kit::Entity;
use koyo_agent::ids::{ItemId, ThreadId, Time};
use koyo_agent::methods::ThreadSnapshot;
use koyo_agent::model::{Item, ItemBody, ItemStatus, Subagent, Usage};
use koyo_agent::replica::Replica;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use crate::chat::thread::ChatThread;
use super::once;
use crate::settings;
use crate::theme::{UseDarkTheme, UseLightTheme};
use crate::visual::{Drawn, Result, checkout};

const OUT: &str = ".artifacts/qa/chat-details";
const SAID: &str = "Audit the repository.";
const PATIENCE: Duration = Duration::from_secs(20);
/// As narrow as the sidebar goes.
const NARROW: f32 = 240.;

/// `said` as what the agent host would have said by it.
fn read<Said: DeserializeOwned>(said: Value) -> Result<Said> {
    serde_json::from_value(said).map_err(|error| error.to_string())
}

/// The time `seconds` ago.
fn ago(seconds: i64) -> Time {
    let at = Utc::now() - TimeDelta::seconds(seconds);
    Time(at.to_rfc3339_opts(SecondsFormat::Millis, true))
}

/// A subagent asked to do `description`, from and until so many seconds ago.
fn subagent(like: &Item, ordinal: u64, asked: (&str, &str), from: i64, until: Option<i64>) -> Item {
    let (id, description) = asked;
    let status = if until.is_some() { ItemStatus::Completed } else { ItemStatus::Running };
    Item {
        id: ItemId(id.into()),
        ordinal: like.ordinal + ordinal,
        status,
        body: ItemBody::Subagent(Box::new(Subagent {
            description: description.into(),
            agent_type: None,
            summary: None,
            thread_id: Some(ThreadId(format!("child-{id}"))),
            progress: None,
            usage: None,
            started_at: Some(ago(from)),
            ended_at: until.map(ago),
        })),
        ..like.clone()
    }
}

/// What `replica` holds, its conversation `held` of what Gemini can, with `subagents` besides.
fn snapshot(replica: &Replica, held: u64, subagents: Vec<Item>) -> ThreadSnapshot {
    let mut runs = replica.runs.clone();
    if let Some(run) = runs.last_mut() {
        run.usage = Some(Usage {
            input_tokens: 0,
            output_tokens: 0,
            cache_read_tokens: 0,
            cache_creation_tokens: 0,
            cost_usd: None,
            context_tokens: Some(held),
            context_window: Some(1_048_000),
        });
    }
    let said = replica.items.iter().filter(|item| item.body.subagent().is_none());
    let mut thread = replica.thread.clone();
    thread.provider = "antigravity".into();
    ThreadSnapshot {
        thread,
        beside: replica.beside,
        runs,
        items: said.cloned().chain(subagents).collect(),
        requests: replica.requests.clone(),
    }
}

/// The chat of the phone's `antigravity-info`.
fn swarming(replica: &Replica, like: &Item) -> Result<ThreadSnapshot> {
    let member = |name, state| {
        json!({"name": name, "role": "worker", "state": state, "model": null, "workspace": null,
               "task": null, "threadId": null, "lastSeq": 4})
    };
    let post = |seq| {
        json!({"seq": seq, "author": "alpha", "text": "Done", "kind": null, "channel": null,
               "at": null})
    };
    let subagents = vec![
        subagent(like, 1, ("alpha", "alpha · Inspect README.md"), 260, Some(140)),
        subagent(like, 2, ("beta", "beta · Inspect git history"), 141, None),
    ];
    let mut shown = snapshot(replica, 24_000, subagents);
    shown.thread.swarm = Some(read(json!({
        "id": "swarm-1", "title": "Repo Audit", "goal": null, "threads": [],
        "members": [member("alpha", "waiting"), member("beta", "working"),
                    member("coordinator", "waiting")],
        "posts": [post(1), post(4), post(5)], "screenshots": [],
    }))?);
    shown.thread.artifacts = read(json!([{
        "path": "/tmp/implementation_plan.md", "title": "Antigravity UI Verification Plan",
        "summary": "Verification plan covering subagents, Swarm Board, and structured Markdown \
                    artifacts.",
        "userFacing": true, "requestFeedback": true, "content": null,
    }]))?;
    shown.thread.agent = Some("reviewer".into());
    shown.thread.additional_directories = vec!["/Users/me/docs".into()];
    Ok(shown)
}

/// The chat of the phone's `antigravity-orchestrator`.
fn orchestrating(replica: &Replica, like: &Item) -> Result<ThreadSnapshot> {
    let subagents = vec![subagent(like, 1, ("qa", "QA Worker Group A"), 200, None)];
    let mut shown = snapshot(replica, 189_000, subagents);
    shown.thread.orchestrator = Some(read(json!({
        "phase": "executing", "plannerModel": "Gemini Carbon", "executorModel": "Gemini Helium",
        "activeModel": null, "handoffs": 2, "planPath": "orchestrator://plan",
    }))?);
    Ok(shown)
}

/// Has `thread` hold what `made` makes of what it holds, and draws it.
fn hold(
    drawn: &mut Drawn,
    thread: &Entity<ChatThread>,
    made: impl FnOnce(&Replica, &Item) -> Result<ThreadSnapshot>,
) -> Result<()> {
    drawn.cx.update(|cx| {
        thread.update(cx, |thread, cx| {
            let replica = thread.replica().ok_or("the chat isn't open")?;
            let like = replica.items.last().ok_or("the chat has said nothing")?;
            let snapshot = made(replica, like)?;
            thread.opened(Ok(snapshot), cx);
            Ok::<_, String>(())
        })
    })?;
    drawn.draw()?;
    drawn.draw()
}

/// Saves the card as `name`, light and dark.
fn both(drawn: &mut Drawn, name: &str, saved: &mut Vec<PathBuf>) -> Result<()> {
    saved.push(drawn.save(&format!("{name}-light.png"))?);
    drawn.cx.update(|cx| cx.dispatch_action(&UseDarkTheme));
    drawn.draw()?;
    saved.push(drawn.save(&format!("{name}-dark.png"))?);
    drawn.cx.update(|cx| cx.dispatch_action(&UseLightTheme));
    drawn.draw()
}

/// A chat the fake provider has answered, shown.
fn answered(drawn: &mut Drawn) -> Result<Entity<ChatThread>> {
    let id = drawn.chat_saying(&checkout()?, SAID)?;
    once(drawn, &id, PATIENCE, |replica| replica.items.len() > 1 && !replica.work().any())
}

pub(super) fn draw() -> Result<Vec<String>> {
    let mut drawn = Drawn::open_on_checkout(OUT, &[])?;
    let mut saved = Vec::new();
    let thread = answered(&mut drawn)?;
    hold(&mut drawn, &thread, swarming)?;
    both(&mut drawn, "info", &mut saved)?;
    drawn.cx.update(|cx| {
        settings::update(cx, |settings| settings.chat_details.width = Some(NARROW));
    });
    drawn.draw()?;
    saved.push(drawn.save("info-narrow.png")?);
    drawn.cx.update(|cx| settings::update(cx, |settings| settings.chat_details.width = None));
    let thread = answered(&mut drawn)?;
    hold(&mut drawn, &thread, orchestrating)?;
    both(&mut drawn, "orchestrator", &mut saved)?;
    let mut said = saved.iter().map(|path| format!("saved {}", path.display())).collect();
    crate::visual::stop_host(&mut said);
    Ok(said)
}
