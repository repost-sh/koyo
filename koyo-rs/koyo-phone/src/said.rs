//! What each row of an open thread says (`docs/chat.md` 5.3), in the words the Mac's timeline
//! says it with (`koyo_agent_wire::words`), for the app to show beside what the row's items hold:
//! a row of work its line, or its summary and a line for each item; a settled run's work the line
//! it's folded behind and the lines of the work under it, laid out as the timeline lays out that
//! work opened; a request settled, a compaction, a notice, a failure, a stop and the files a run
//! changed what became of them.

use koyo_agent_wire::protocol::model::{Item, ItemBody, Run};
use koyo_agent_wire::protocol::requests::{RequestPayload, RequestStatus};
use koyo_agent_wire::replica::Replica;
use koyo_agent_wire::timeline::{Row, RowKind};
use koyo_agent_wire::words::{
    UNKNOWN_ITEM, UNKNOWN_REQUEST, approval_line, compaction_line, failure_line, files_line,
    fold_line, live_line, plan_outcome, question_lines, stopped_line, subagent_detail, work_line,
    work_summary,
};
use serde::{Deserialize, Serialize};

/// What a row says: its line, and a line for each of the items it groups, in their order.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Words {
    pub line: Option<String>,
    pub lines: Vec<String>,
}

impl Words {
    fn line(line: impl Into<String>) -> Words {
        Words {
            line: Some(line.into()),
            lines: Vec::new(),
        }
    }
}

/// What `row` of `replica` says, `opened` the replica's rows with every run's work out in the
/// open, where a folded run's work is laid out.
pub fn said(row: &Row, replica: &Replica, opened: &[Row]) -> Words {
    let cwd = replica.thread.cwd.as_str();
    let item = |at: &usize| replica.items.get(*at);
    let run = |at: &usize| replica.runs.get(*at);
    match &row.kind {
        RowKind::User { .. } | RowKind::Answer { .. } | RowKind::Queued { .. } => Words::default(),
        RowKind::Work { items } => {
            let work: Vec<&Item> = items.iter().filter_map(item).collect();
            match work.as_slice() {
                [only] => Words::line(work_line(only, cwd)),
                several => Words {
                    line: Some(work_summary(several.iter().copied())),
                    lines: several.iter().map(|item| work_line(item, cwd)).collect(),
                },
            }
        }
        RowKind::Subagents { items } => Words {
            line: None,
            lines: (items.iter().filter_map(item))
                .map(|item| match &item.body {
                    ItemBody::Subagent(agent) => {
                        subagent_detail(item.status, agent).unwrap_or_default()
                    }
                    _ => String::new(),
                })
                .collect(),
        },
        RowKind::Live { item: working_on } => {
            Words::line(live_line(working_on.as_ref().and_then(item), cwd))
        }
        RowKind::Fold { run: at } => run(at).map_or_else(Words::default, |folded| Words {
            line: Some(fold_line(folded, &replica.requests)),
            lines: (folded_work(folded, replica, opened).iter())
                .filter_map(item)
                .map(|work| work_line(work, cwd))
                .collect(),
        }),
        RowKind::Request { request, .. } => {
            replica
                .requests
                .get(*request)
                .map_or_else(Words::default, |asked| match &asked.payload {
                    RequestPayload::Approval(_) if asked.status == RequestStatus::Pending => {
                        Words::default()
                    }
                    RequestPayload::Approval(approval) => {
                        Words::line(approval_line(asked, approval, cwd))
                    }
                    RequestPayload::Question(questions) => Words {
                        line: None,
                        lines: question_lines(asked, &questions.questions),
                    },
                    RequestPayload::Plan { .. } => Words {
                        line: plan_outcome(asked).map(str::to_owned),
                        lines: Vec::new(),
                    },
                    RequestPayload::Unknown(_) => Words::line(UNKNOWN_REQUEST),
                })
        }
        RowKind::Compaction { item: at } => match item(at).map(|item| (&item.body, item.status)) {
            Some((ItemBody::Compaction(compaction), status)) => {
                Words::line(compaction_line(compaction, status))
            }
            _ => Words::default(),
        },
        RowKind::Notice { item: at } => match item(at).map(|item| &item.body) {
            Some(ItemBody::Notice(notice)) => Words::line(notice.text.clone()),
            _ => Words::line(UNKNOWN_ITEM),
        },
        RowKind::Failure { run: at } => {
            Words::line(failure_line(run(at).and_then(|run| run.failure.as_ref())))
        }
        RowKind::Stopped { run: at } => {
            Words::line(stopped_line(run(at).and_then(|run| run.stop.as_ref())))
        }
        RowKind::Files { run: at } => {
            run(at).map_or_else(Words::default, |run| Words::line(files_line(&run.files)))
        }
    }
}

/// The places in `replica`'s items of the work `folded`'s fold shows, in their order: what its
/// rows show in `opened`, the replica's rows with every run's work out in the open.
pub fn folded_work(folded: &Run, replica: &Replica, opened: &[Row]) -> Vec<usize> {
    (opened.iter())
        .filter_map(|row| match &row.kind {
            RowKind::Work { items } => Some(items),
            _ => None,
        })
        .flatten()
        .copied()
        .filter(|at| (replica.items.get(*at)).is_some_and(|work| work.run_id == folded.id))
        .collect()
}
