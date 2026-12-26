//! What each row of an open thread says (`docs/chat.md` 5.3), in the words the Mac's timeline
//! says it with (`koyo_chat_api::words`), for the app to show beside what the row's items hold:
//! a row of several items of work their summary, each item's own line going with it
//! (`WorkShown`); a settled run's work the line it's folded behind; what each subagent is at; a
//! request settled, a compaction, a notice, a failure, a stop and the files a run changed what
//! became of them.

use koyo_chat_api::model::ItemBody;
use koyo_chat_api::requests::{RequestPayload, RequestStatus};
use koyo_chat_api::replica::Replica;
use koyo_chat_api::timeline::{Row, RowKind};
use koyo_chat_api::words::{
    UNKNOWN_ITEM, UNKNOWN_REQUEST, approval_line, compaction_line, failure_line, files_line,
    fold_line, live_line, plan_outcome, question_lines, stopped_line, subagent_detail,
    unread_line, work_summary,
};
use serde::{Deserialize, Serialize};

/// What a row says: its line, and a line for each of the subagents it lists or the questions it
/// asked, in their order.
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

/// What `row` of `replica` says.
pub fn said(row: &Row, replica: &Replica) -> Words {
    let cwd = replica.thread.cwd.as_str();
    let item = |at: &usize| replica.items.get(*at);
    let run = |at: &usize| replica.runs.get(*at);
    match &row.kind {
        RowKind::User { .. } | RowKind::Answer { .. } | RowKind::Queued { .. } => Words::default(),
        RowKind::Unread { count } => Words::line(unread_line(*count)),
        RowKind::Work { items } => match items.as_slice() {
            [_] => Words::default(),
            several => Words::line(work_summary(several.iter().filter_map(item))),
        },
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
        RowKind::Fold { run: at } => run(at).map_or_else(Words::default, |folded| {
            Words::line(fold_line(folded, &replica.requests))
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
                    RequestPayload::Unknown => Words::line(UNKNOWN_REQUEST),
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
