//! How a row says what it shows, as a person would: what a tool did, how long it took, why a run
//! failed. What goes with the words, such as an icon, is the app's.

use crate::ids::Time;
use crate::methods::{Catalog, Model, listed};
use crate::model::{
    Compaction, Effort, Failure, FailureKind, Item, ItemBody, ItemStatus, Mode, Run, SubagentUsage,
    TodoStatus, Tool, ToolFamily,
};
use crate::requests::{
    Answer, Approval, Decision, PlanDecision, Question, Request, RequestPayload, RequestStatus,
    Response,
};
use crate::swarm::{Orchestrator, OrchestratorPhase, Swarm, SwarmMemberState};

mod marks;
mod progress;

pub use marks::{
    UNKNOWN_ITEM, UNKNOWN_REQUEST, WORKING, compaction_line, failure_line, files_line, fold_line,
    stopped_line, subagent_detail, unread_line,
};
pub use progress::{
    PlanNote, percent, phase_count, plan_count, plan_doubted_at, plan_stale, plan_time, span,
    step_time,
};

/// What shows under a final answer: "Opus 5.5 · High", the model as `catalog` calls the
/// one it ran on, which for a run that chose none is the one a chat that chose none says it runs
/// on; or its id, if it's no longer listed.
pub fn answer_meta(run: &Run, catalog: &Catalog) -> String {
    let model = (catalog.model(run.model.as_deref()))
        .map(|model| model_name(model).to_owned())
        .or_else(|| run.model.clone());
    let parts = [
        model,
        run.effort.map(|effort| effort_label(effort).to_owned()),
    ];
    parts.into_iter().flatten().collect::<Vec<_>>().join(" · ")
}

/// What model `id` goes by in `models`, or its id if it isn't listed.
pub fn model_called(id: &str, models: &[Model]) -> String {
    listed(models, id).map_or_else(|| id.to_owned(), |model| model_name(model).to_owned())
}

/// What a model goes by, less what the catalog says of it in brackets.
pub fn model_name(model: &Model) -> &str {
    model.label.split(" (").next().unwrap_or(&model.label)
}

/// What a model's row in a list says: its name, and what it runs if that isn't in its name.
pub fn row_name(model: &Model) -> String {
    if model.name.contains(model_name(model)) {
        model.name.clone()
    } else {
        format!("{} · {}", model.name, model_name(model))
    }
}

pub fn effort_label(effort: Effort) -> &'static str {
    match effort {
        Effort::Low => "Low",
        Effort::Medium => "Medium",
        Effort::High => "High",
        Effort::Xhigh => "Extra high",
        Effort::Max => "Max",
    }
}

/// A context window size as a person reads it: "256K", "500K", "1M".
pub fn context_window_label(tokens: u64) -> String {
    if tokens >= 1_000_000 && tokens.is_multiple_of(1_000_000) {
        format!("{}M", tokens / 1_000_000)
    } else if tokens >= 1_000 {
        format!("{}K", tokens / 1_000)
    } else {
        tokens.to_string()
    }
}

fn parsed(time: &Time) -> Option<chrono::DateTime<chrono::FixedOffset>> {
    chrono::DateTime::parse_from_rfc3339(&time.0).ok()
}

/// A time of day, here.
pub fn clock(time: &Time) -> Option<String> {
    let at = parsed(time)?.with_timezone(&chrono::Local);
    Some(at.format("%H:%M").to_string())
}

/// The day and the time of day something was kept, here: "23 December 20:12".
pub fn kept_on(time: &Time) -> Option<String> {
    let at = parsed(time)?.with_timezone(&chrono::Local);
    Some(at.format("%-d %B %H:%M").to_string())
}

/// How long a settled run took of the agent's own time: what it waited on a person for isn't work.
/// It doesn't wait on a plan, which is answered after the run; nor past its end on a question left
/// when the host stopped.
pub fn worked_for(run: &Run, requests: &[Request]) -> Option<String> {
    let started = parsed(run.started_at.as_ref()?)?;
    let ended = parsed(run.ended_at.as_ref()?)?;
    let waited: i64 = (requests.iter())
        .filter(|request| request.run_id == run.id)
        .filter(|request| !matches!(request.payload, RequestPayload::Plan { .. }))
        .filter_map(|request| {
            let answered = parsed(request.resolved_at.as_ref()?)?.min(ended);
            Some((answered - parsed(&request.created_at)?).num_seconds())
        })
        .sum();
    let worked = (ended - started).num_seconds() - waited;
    Some(duration(worked.max(1).unsigned_abs()))
}

pub fn mode_label(mode: Mode) -> &'static str {
    match mode {
        Mode::Ask => "Ask",
        Mode::AcceptEdits => "Accept edits",
        Mode::Auto => "Auto",
        Mode::FullAccess => "Full access",
    }
}

/// How full a conversation is, in percent, when it's about to want compacting.
pub const NEARLY_FULL: u8 = 90;

/// How full a conversation is, as far as it can be.
pub fn context_percent(held: u64, room: u64) -> u8 {
    let percent = held.saturating_mul(100).checked_div(room).unwrap_or(0);
    u8::try_from(percent.min(100)).unwrap_or(100)
}

/// How full the conversation is: "42 % · 84k of 200k".
pub fn context_line(held: u64, room: u64) -> String {
    let percent = context_percent(held, room);
    format!("{percent} % · {} of {}", tokens(held), tokens(room))
}

/// How many messages a queue holds for a person to let go or take off, as the composer says it
/// once a stop, a failure or a restart `held` them: "2 queued messages are waiting". Nothing
/// while the queue goes on by itself, or holds none.
pub fn held_queue(held: bool, count: usize) -> Option<String> {
    match count {
        _ if !held => None,
        0 => None,
        1 => Some("1 queued message is waiting".to_owned()),
        _ => Some(format!("{count} queued messages are waiting")),
    }
}

/// A length of time as a person says it: "41s", "1m 3s", "2h 5m".
pub fn duration(seconds: u64) -> String {
    if seconds < 60 {
        format!("{seconds}s")
    } else if seconds < 3600 {
        format!("{}m {}s", seconds / 60, seconds % 60)
    } else {
        format!("{}h {}m", seconds / 3600, seconds % 3600 / 60)
    }
}

/// How a subagent is doing, or a run of a thread of one.
pub fn subagent_status(status: ItemStatus) -> &'static str {
    match status {
        ItemStatus::Pending | ItemStatus::Running => "Running",
        ItemStatus::Completed => "Completed",
        ItemStatus::Failed => "Failed",
        ItemStatus::Declined => "Declined",
        ItemStatus::Interrupted => "Stopped",
    }
}

/// How a subagent is doing and for how long, from `started` to `ended` or `now` while it goes on:
/// "Running · 41s".
pub fn subagent_line(
    doing: &str,
    started: Option<&Time>,
    ended: Option<&Time>,
    now: chrono::DateTime<chrono::Utc>,
) -> String {
    let took = (started.and_then(|started| elapsed(started, ended, now)))
        .map(|seconds| duration(seconds.max(0).unsigned_abs()));
    took.map_or_else(|| doing.to_owned(), |took| format!("{doing} · {took}"))
}

/// How many seconds went by from `started` to `ended`, or to `now` while it goes on.
fn elapsed(
    started: &Time,
    ended: Option<&Time>,
    now: chrono::DateTime<chrono::Utc>,
) -> Option<i64> {
    let started = parsed(started)?;
    let until = match ended {
        Some(ended) => parsed(ended)?,
        None => now.fixed_offset(),
    };
    Some((until - started).num_seconds())
}

/// What a subagent's used so far, as a person says it.
pub fn subagent_used(usage: &SubagentUsage) -> String {
    let tools = match usage.tools {
        1 => "1 tool".to_owned(),
        many => format!("{many} tools"),
    };
    format!("{tools} · {} tokens", tokens(usage.tokens))
}

/// A number of tokens as a person says it: "31k".
fn tokens(count: u64) -> String {
    if count < 1000 {
        count.to_string()
    } else {
        format!("{}k", count / 1000)
    }
}

pub fn compacted(compaction: &Compaction) -> String {
    match (compaction.before, compaction.after) {
        (Some(before), Some(after)) => {
            format!(
                "Context compacted · {} → {} tokens",
                tokens(before),
                tokens(after)
            )
        }
        _ => "Context compacted".to_owned(),
    }
}

pub fn failed(failure: &Failure) -> String {
    match (failure.kind, failure.retry_at.as_ref().and_then(clock)) {
        (FailureKind::UsageLimit, Some(at)) => format!("Usage limit reached · resets {at}"),
        (FailureKind::UsageLimit, None) => "Usage limit reached".to_owned(),
        _ => failure.message.clone(),
    }
}

/// One sentence for work done together: "Read 3 files and ran 2 commands", or "Thought" for
/// nothing but thinking.
pub fn work_summary<'a>(items: impl Iterator<Item = &'a Item>) -> String {
    let mut counts: Vec<(ToolFamily, usize)> = Vec::new();
    let mut declined = 0;
    let mut thought = false;
    for item in items {
        thought |= matches!(item.body, ItemBody::Reasoning(_));
        if item.status == ItemStatus::Declined {
            declined += 1;
            continue;
        }
        let Some(family) = family_of(item) else {
            continue;
        };
        match counts.iter_mut().find(|(counted, _)| *counted == family) {
            Some((_, count)) => *count += 1,
            None => counts.push((family, 1)),
        }
    }
    let thoughts = thought.then(|| "thought".to_owned());
    let done = counts.iter().map(|(family, count)| did(*family, *count));
    let parts: Vec<String> = thoughts.into_iter().chain(done).collect();
    let mut sentence = String::new();
    let last = parts.len().saturating_sub(1);
    for (at, part) in parts.iter().enumerate() {
        if at > 0 {
            sentence.push_str(if at == last { " and " } else { ", " });
        }
        sentence.push_str(part);
    }
    let mut letters = sentence.chars();
    let first = letters
        .next()
        .map(|first| first.to_uppercase().chain(letters).collect::<String>());
    match (first, declined) {
        (Some(done), 0) => done,
        (Some(done), declined) => format!("{done} · {declined} declined"),
        (None, 0) => "Worked".to_owned(),
        (None, declined) => format!("{declined} declined"),
    }
}

/// What an item of work counts as in a sentence; thinking is said, not counted.
fn family_of(item: &Item) -> Option<ToolFamily> {
    match &item.body {
        ItemBody::Tool(tool) => Some(tool.family),
        ItemBody::Todos(_) => Some(ToolFamily::Todo),
        _ => None,
    }
}

fn did(family: ToolFamily, count: usize) -> String {
    let (verb, one, many) = match family {
        ToolFamily::Command => ("ran", "a command", "commands"),
        ToolFamily::Read => ("read", "a file", "files"),
        ToolFamily::Edit => ("changed", "a file", "files"),
        ToolFamily::Search => ("ran", "a search", "searches"),
        ToolFamily::Mcp => ("called", "a tool", "tools"),
        ToolFamily::Agent => ("ran", "an agent", "agents"),
        ToolFamily::Skill => ("used", "a skill", "skills"),
        ToolFamily::Other => ("used", "a tool", "tools"),
        ToolFamily::Web => return "searched the web".to_owned(),
        ToolFamily::Todo => return "updated the to-dos".to_owned(),
    };
    if count == 1 {
        format!("{verb} {one}")
    } else {
        format!("{verb} {count} {many}")
    }
}

/// What a tool's line says: "Ran cargo test", "Running cargo test", "Read src/main.rs", with
/// paths under `cwd` relative to it.
pub fn tool_line(tool: &Tool, status: ItemStatus, cwd: &str) -> String {
    let running = status == ItemStatus::Running || status == ItemStatus::Pending;
    let (doing, done) = match tool.family {
        ToolFamily::Command => ("Running", "Ran"),
        ToolFamily::Read => ("Reading", "Read"),
        ToolFamily::Edit => ("Editing", "Edited"),
        ToolFamily::Search => ("Searching for", "Searched for"),
        ToolFamily::Web => ("Searching the web for", "Searched the web for"),
        ToolFamily::Mcp => ("Calling", "Called"),
        ToolFamily::Skill | ToolFamily::Other => ("Using", "Used"),
        ToolFamily::Todo => return "Updated the to-dos".to_owned(),
        ToolFamily::Agent => return tool.label.clone(),
    };
    let what = from_checkout(&tool.label, cwd);
    if status == ItemStatus::Declined {
        return what;
    }
    let verb = if running { doing } else { done };
    format!("{verb} {what}")
}

/// What's left of an approval once it's no longer waiting: "Allowed cargo test", in the person's
/// words if they gave any.
pub fn approval_line(request: &Request, approval: &Approval, cwd: &str) -> String {
    let what = from_checkout(&approval.label, cwd);
    let Some(Answer::Response(Response::Approval { decision, message })) = &request.answer else {
        return format!("No longer asked: {what}");
    };
    match (decision, message) {
        (Decision::Allow, _) => format!("Allowed {what}"),
        (Decision::AllowSession, _) => format!("Allowed {what} for this chat"),
        (Decision::Deny, Some(message)) => format!("Denied {what}: {message}"),
        (Decision::Deny, None) => format!("Denied {what}"),
        (Decision::Cancel, _) => format!("Stopped at {what}"),
    }
}

/// What's said of a question's request, a line for each thing it asks: what was asked while it
/// waits, and what the person said once it's answered.
pub fn question_lines(request: &Request, questions: &[Question]) -> Vec<String> {
    let line = |question: &Question| {
        let what = &question.text;
        match &request.answer {
            Some(Answer::Response(Response::Question { answers })) => {
                match answers
                    .get(&question.id)
                    .filter(|chosen| !chosen.is_empty())
                {
                    Some(chosen) => format!("{}: {}", question.header, chosen.join(", ")),
                    None => format!("Skipped: {what}"),
                }
            }
            Some(Answer::Message { .. }) => format!("Answered by your message: {what}"),
            _ if request.status == RequestStatus::Pending => format!("Asked: {what}"),
            _ => format!("No longer asked: {what}"),
        }
    };
    questions.iter().map(line).collect()
}

/// A plan's title, its first heading, and what's to show under it: the rest if it starts with
/// that heading, or else all of it.
pub fn plan_parts(markdown: &str) -> (Option<&str>, &str) {
    let start = markdown.trim_start();
    let (first, rest) = start.split_once('\n').unwrap_or((start, ""));
    match heading(first) {
        Some(title) => (Some(title), rest.trim_start()),
        None => (markdown.lines().find_map(heading), markdown),
    }
}

/// The words of a line of markdown that's a heading.
fn heading(line: &str) -> Option<&str> {
    let words = line.trim_start_matches('#');
    (words.len() < line.len() && words.starts_with(' ')).then(|| words.trim())
}

/// What became of a plan, once something did: nothing's said of one still waiting.
pub fn plan_outcome(request: &Request) -> Option<&'static str> {
    match request.answer.as_ref()? {
        Answer::Response(Response::Plan { decision }) => Some(match decision {
            PlanDecision::Implement => "Implemented",
            PlanDecision::Dismiss => "Dismissed",
        }),
        Answer::Message { .. } => Some("Refined by your message"),
        _ => None,
    }
}

/// `text` with the paths under `cwd` relative to it.
fn from_checkout(text: &str, cwd: &str) -> String {
    text.replace(&format!("{}/", cwd.trim_end_matches('/')), "")
}

/// What a thought is called, where what it said isn't shown.
pub const THOUGHT: &str = "Thought";

/// What opens the `hidden` lines of what a tool printed that a preview leaves out.
pub fn more_lines(hidden: usize) -> String {
    format!("{hidden} more lines")
}

/// What the line of an item of work says.
pub fn work_line(item: &Item, cwd: &str) -> String {
    match &item.body {
        ItemBody::Tool(tool) => tool_line(tool, item.status, cwd),
        ItemBody::Reasoning(text) => {
            let last = text.text.lines().rfind(|line| !line.trim().is_empty());
            last.unwrap_or(THOUGHT).trim().to_owned()
        }
        ItemBody::Todos(todos) => {
            let done = (todos.todos.iter()).filter(|todo| todo.status == TodoStatus::Completed);
            format!(
                "Updated the to-dos · {} of {} done",
                done.count(),
                todos.todos.len()
            )
        }
        _ => "Worked".to_owned(),
    }
}

/// What the live row says of what a run is working on, if it's working on anything yet.
pub fn live_line(item: Option<&Item>, cwd: &str) -> String {
    match item.map(|item| &item.body) {
        Some(ItemBody::Tool(tool)) => tool_line(tool, ItemStatus::Running, cwd),
        Some(ItemBody::Reasoning(_)) => "Thinking".to_owned(),
        _ => "Working".to_owned(),
    }
}

/// Active phase label for an Orchestrator turn.
pub fn orchestrator_phase(phase: OrchestratorPhase) -> &'static str {
    match phase {
        OrchestratorPhase::Planning => "Planning",
        OrchestratorPhase::Executing => "Executing",
    }
}

/// Paired planner and executor model label (`"Gemini Carbon → Gemini Helium"`).
pub fn orchestrator_models(orch: &Orchestrator) -> String {
    match (&orch.planner_model, &orch.executor_model) {
        (Some(planner), Some(executor)) => format!("{planner} → {executor}"),
        (Some(planner), None) => planner.clone(),
        (None, Some(executor)) => executor.clone(),
        (None, None) => String::new(),
    }
}

/// How a swarm is doing: "1 of 3 working · 3 posts", or "3 members · 3 posts" while none works.
pub fn swarm_line(swarm: &Swarm) -> String {
    let (members, posts) = (swarm.members.len(), swarm.posts.len());
    let at_work = swarm.members.iter().filter(|member| member.state == SwarmMemberState::Working);
    match at_work.count() {
        0 => format!("{members} members · {posts} posts"),
        working => format!("{working} of {members} working · {posts} posts"),
    }
}

/// Count of planner-to-executor handoffs (`"1 handoff"`, `"2 handoffs"`).
pub fn orchestrator_handoffs(count: u64) -> String {
    if count == 1 {
        "1 handoff".to_owned()
    } else {
        format!("{count} handoffs")
    }
}
