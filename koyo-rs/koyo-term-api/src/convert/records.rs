//! A terminal's records.

use std::path::PathBuf;

use koyo_proto::term::v1 as pb;

use super::{Invalid, cells, required, text};
use crate::protocol::{Account, WorktreeSummary};
use crate::terminal::{
    Actor, ActorKind, CliChat, Control, Controller, Exit, Handle, NameFrom, Pinned, Progress,
    Selector, Size, Status, TerminalRecord, TerminalSummary, WorktreeRef,
};

impl From<&WorktreeRef> for pb::WorktreeRef {
    fn from(worktree: &WorktreeRef) -> Self {
        pb::WorktreeRef {
            path: text(&worktree.path),
            repo_main: text(&worktree.repo_main),
            branch: worktree.branch.clone(),
        }
    }
}

impl From<pb::WorktreeRef> for WorktreeRef {
    fn from(worktree: pb::WorktreeRef) -> Self {
        WorktreeRef {
            path: PathBuf::from(worktree.path),
            repo_main: PathBuf::from(worktree.repo_main),
            branch: worktree.branch,
        }
    }
}

impl From<&Selector> for pb::Selector {
    fn from(selector: &Selector) -> Self {
        use pb::selector::Kind;
        let kind = match selector {
            Selector::Current => Kind::Current(pb::Current {}),
            Selector::Main => Kind::Main(pb::Main {}),
            Selector::Path(folder) => Kind::Path(text(folder)),
            Selector::Branch(branch) => Kind::Branch(branch.clone()),
            Selector::Name(name) => Kind::Name(name.clone()),
        };
        pb::Selector { kind: Some(kind) }
    }
}

impl TryFrom<pb::Selector> for Selector {
    type Error = Invalid;

    fn try_from(selector: pb::Selector) -> Result<Self, Invalid> {
        use pb::selector::Kind;
        Ok(match required(selector.kind, "selector")? {
            Kind::Current(_) => Selector::Current,
            Kind::Main(_) => Selector::Main,
            Kind::Path(folder) => Selector::Path(PathBuf::from(folder)),
            Kind::Branch(branch) => Selector::Branch(branch),
            Kind::Name(name) => Selector::Name(name),
        })
    }
}

impl From<Size> for pb::Size {
    fn from(size: Size) -> Self {
        pb::Size {
            cols: size.cols.into(),
            rows: size.rows.into(),
            cell_width_px: size.cell_width_px,
            cell_height_px: size.cell_height_px,
        }
    }
}

impl TryFrom<pb::Size> for Size {
    type Error = Invalid;

    fn try_from(size: pb::Size) -> Result<Self, Invalid> {
        Ok(Size {
            cols: cells(size.cols, "cols")?,
            rows: cells(size.rows, "rows")?,
            cell_width_px: size.cell_width_px,
            cell_height_px: size.cell_height_px,
        })
    }
}

impl From<&Pinned> for pb::Pinned {
    fn from(pinned: &Pinned) -> Self {
        pb::Pinned {
            cols: pinned.cols.into(),
            rows: pinned.rows.into(),
            by: Some((&pinned.by).into()),
        }
    }
}

impl TryFrom<pb::Pinned> for Pinned {
    type Error = Invalid;

    fn try_from(pinned: pb::Pinned) -> Result<Self, Invalid> {
        Ok(Pinned {
            cols: cells(pinned.cols, "cols")?,
            rows: cells(pinned.rows, "rows")?,
            by: required(pinned.by, "by")?.into(),
        })
    }
}

impl From<&Actor> for pb::Actor {
    fn from(actor: &Actor) -> Self {
        let kind = match actor.kind {
            ActorKind::Human => pb::ActorKind::Human,
            ActorKind::Agent => pb::ActorKind::Agent,
            ActorKind::System => pb::ActorKind::System,
        };
        pb::Actor {
            kind: kind.into(),
            id: actor.id.clone(),
            label: actor.label.clone(),
        }
    }
}

impl From<pb::Actor> for Actor {
    fn from(actor: pb::Actor) -> Self {
        let kind = match pb::ActorKind::try_from(actor.kind) {
            Ok(pb::ActorKind::Human) => ActorKind::Human,
            Ok(pb::ActorKind::Agent) => ActorKind::Agent,
            Ok(pb::ActorKind::System | pb::ActorKind::Unspecified) | Err(_) => ActorKind::System,
        };
        Actor {
            kind,
            id: actor.id,
            label: actor.label,
        }
    }
}

impl From<Status> for pb::Status {
    fn from(status: Status) -> Self {
        match status {
            Status::Unknown => pb::Status::Unspecified,
            Status::Running => pb::Status::Running,
            Status::Idle => pb::Status::Idle,
            Status::NeedsInput => pb::Status::NeedsInput,
            Status::Exited => pb::Status::Exited,
        }
    }
}

/// A status as the wire numbers it; one this side doesn't know is unknown.
pub fn status(number: i32) -> Status {
    match pb::Status::try_from(number) {
        Ok(pb::Status::Running) => Status::Running,
        Ok(pb::Status::Idle) => Status::Idle,
        Ok(pb::Status::NeedsInput) => Status::NeedsInput,
        Ok(pb::Status::Exited) => Status::Exited,
        Ok(pb::Status::Unspecified) | Err(_) => Status::Unknown,
    }
}

impl From<Progress> for pb::Progress {
    fn from(progress: Progress) -> Self {
        let (state, percent) = match progress {
            Progress::Percent(percent) => (pb::ProgressState::Percent, Some(percent)),
            Progress::Indeterminate => (pb::ProgressState::Indeterminate, None),
            Progress::Error(percent) => (pb::ProgressState::Error, percent),
            Progress::Paused(percent) => (pb::ProgressState::Paused, percent),
        };
        pb::Progress {
            state: state.into(),
            percent: percent.map(u32::from),
        }
    }
}

impl From<pb::Progress> for Progress {
    fn from(progress: pb::Progress) -> Self {
        let percent = progress
            .percent
            .map(|percent| u8::try_from(percent.min(100)).unwrap_or(100));
        match pb::ProgressState::try_from(progress.state) {
            Ok(pb::ProgressState::Percent) => Progress::Percent(percent.unwrap_or(0)),
            Ok(pb::ProgressState::Error) => Progress::Error(percent),
            Ok(pb::ProgressState::Paused) => Progress::Paused(percent),
            Ok(pb::ProgressState::Indeterminate | pb::ProgressState::Unspecified) | Err(_) => {
                Progress::Indeterminate
            }
        }
    }
}

impl From<&Controller> for pb::Controller {
    fn from(controller: &Controller) -> Self {
        use pb::controller::Kind;
        let kind = match controller {
            Controller::Human { actor, since_ms } => Kind::Human(pb::HumanControl {
                actor: Some(actor.into()),
                since_ms: *since_ms,
            }),
            Controller::Agent {
                actor,
                since_ms,
                lease_until_ms,
                reason,
            } => Kind::Agent(pb::AgentControl {
                actor: Some(actor.into()),
                since_ms: *since_ms,
                lease_until_ms: *lease_until_ms,
                reason: reason.clone(),
            }),
        };
        pb::Controller { kind: Some(kind) }
    }
}

impl TryFrom<pb::Controller> for Controller {
    type Error = Invalid;

    fn try_from(controller: pb::Controller) -> Result<Self, Invalid> {
        use pb::controller::Kind;
        Ok(match required(controller.kind, "controller")? {
            Kind::Human(human) => Controller::Human {
                actor: required(human.actor, "actor")?.into(),
                since_ms: human.since_ms,
            },
            Kind::Agent(agent) => Controller::Agent {
                actor: required(agent.actor, "actor")?.into(),
                since_ms: agent.since_ms,
                lease_until_ms: agent.lease_until_ms,
                reason: agent.reason,
            },
        })
    }
}

impl From<&Control> for pb::Control {
    fn from(control: &Control) -> Self {
        pb::Control {
            holder: control.holder.as_ref().map(Into::into),
            observers: control.observers.iter().map(Into::into).collect(),
        }
    }
}

impl TryFrom<pb::Control> for Control {
    type Error = Invalid;

    fn try_from(control: pb::Control) -> Result<Self, Invalid> {
        Ok(Control {
            holder: control.holder.map(TryInto::try_into).transpose()?,
            observers: control.observers.into_iter().map(Into::into).collect(),
        })
    }
}

impl From<Exit> for pb::Exit {
    fn from(exit: Exit) -> Self {
        pb::Exit {
            code: exit.code,
            signal: exit.signal,
            daemon_restart: exit.daemon_restart,
        }
    }
}

impl From<pb::Exit> for Exit {
    fn from(exit: pb::Exit) -> Self {
        Exit {
            code: exit.code,
            signal: exit.signal,
            daemon_restart: exit.daemon_restart,
        }
    }
}

impl From<&CliChat> for pb::CliChat {
    fn from(chat: &CliChat) -> Self {
        pb::CliChat {
            provider: chat.provider.clone(),
            id: chat.id.clone(),
        }
    }
}

impl From<pb::CliChat> for CliChat {
    fn from(chat: pb::CliChat) -> Self {
        CliChat {
            provider: chat.provider,
            id: chat.id,
        }
    }
}

impl From<Account> for pb::Account {
    fn from(account: Account) -> Self {
        match account {
            Account::InUse => pb::Account::InUse,
            Account::Withheld => pb::Account::Withheld,
        }
    }
}

/// Whether a program runs as the account in use, as the wire numbers it: unless it says it
/// doesn't, it does.
pub fn account(number: i32) -> Account {
    match pb::Account::try_from(number) {
        Ok(pb::Account::Withheld) => Account::Withheld,
        Ok(pb::Account::InUse | pb::Account::Unspecified) | Err(_) => Account::InUse,
    }
}

impl From<TerminalRecord> for pb::Terminal {
    fn from(record: TerminalRecord) -> Self {
        let name_from = match record.name_from {
            NameFrom::Given => pb::NameFrom::Given,
            NameFrom::Made => pb::NameFrom::Made,
        };
        pb::Terminal {
            handle: record.handle.0,
            worktree: record.worktree.as_ref().map(Into::into),
            name: record.name,
            title: record.title,
            cwd: text(&record.cwd),
            runs_in: text(&record.runs_in),
            command: record.command,
            env: record.env.into_iter().collect(),
            account: pb::Account::from(record.account).into(),
            size: Some(record.size.into()),
            labels: record.labels.into_iter().collect(),
            created_ms: record.created_ms,
            created_by: Some((&record.created_by).into()),
            incarnation: record.incarnation,
            pid: record.pid,
            exit: record.exit.map(Into::into),
            status: pb::Status::from(record.status).into(),
            status_reason: record.status_reason,
            last_exit: record.last_exit,
            progress: record.progress.map(Into::into),
            control: Some((&record.control).into()),
            attached_clients: record.attached_clients,
            last_output_ms: record.last_output_ms,
            pinned: record.pinned.as_ref().map(Into::into),
            chat: record.chat.as_ref().map(Into::into),
            name_from: name_from.into(),
            lead: record.lead.as_ref().map(Into::into),
        }
    }
}

impl From<&TerminalRecord> for pb::Terminal {
    fn from(record: &TerminalRecord) -> Self {
        record.clone().into()
    }
}

impl TryFrom<pb::Terminal> for TerminalRecord {
    type Error = Invalid;

    fn try_from(terminal: pb::Terminal) -> Result<Self, Invalid> {
        let name_from = match pb::NameFrom::try_from(terminal.name_from) {
            Ok(pb::NameFrom::Made) => NameFrom::Made,
            Ok(pb::NameFrom::Given | pb::NameFrom::Unspecified) | Err(_) => NameFrom::Given,
        };
        Ok(TerminalRecord {
            handle: Handle(terminal.handle),
            worktree: terminal.worktree.map(Into::into),
            name: terminal.name,
            title: terminal.title,
            cwd: PathBuf::from(terminal.cwd),
            runs_in: PathBuf::from(terminal.runs_in),
            command: terminal.command,
            env: terminal.env.into_iter().collect(),
            account: account(terminal.account),
            size: required(terminal.size, "size")?.try_into()?,
            labels: terminal.labels.into_iter().collect(),
            created_ms: terminal.created_ms,
            created_by: required(terminal.created_by, "created_by")?.into(),
            incarnation: terminal.incarnation,
            pid: terminal.pid,
            exit: terminal.exit.map(Into::into),
            status: status(terminal.status),
            status_reason: terminal.status_reason,
            last_exit: terminal.last_exit,
            progress: terminal.progress.map(Into::into),
            control: terminal
                .control
                .map(TryInto::try_into)
                .transpose()?
                .unwrap_or_default(),
            attached_clients: terminal.attached_clients,
            last_output_ms: terminal.last_output_ms,
            pinned: terminal.pinned.map(TryInto::try_into).transpose()?,
            chat: terminal.chat.map(Into::into),
            name_from,
            lead: terminal.lead.map(Into::into),
        })
    }
}

impl From<TerminalSummary> for pb::TerminalSummary {
    fn from(summary: TerminalSummary) -> Self {
        pb::TerminalSummary {
            terminal: Some(summary.record.into()),
            preview: summary.preview,
        }
    }
}

impl TryFrom<pb::TerminalSummary> for TerminalSummary {
    type Error = Invalid;

    fn try_from(summary: pb::TerminalSummary) -> Result<Self, Invalid> {
        Ok(TerminalSummary {
            record: required(summary.terminal, "terminal")?.try_into()?,
            preview: summary.preview,
        })
    }
}

impl From<&WorktreeSummary> for pb::WorktreeSummary {
    fn from(summary: &WorktreeSummary) -> Self {
        pb::WorktreeSummary {
            worktree: Some((&summary.worktree).into()),
            terminals: summary.terminals,
            needs_input: summary.needs_input,
        }
    }
}

impl TryFrom<pb::WorktreeSummary> for WorktreeSummary {
    type Error = Invalid;

    fn try_from(summary: pb::WorktreeSummary) -> Result<Self, Invalid> {
        Ok(WorktreeSummary {
            worktree: required(summary.worktree, "worktree")?.into(),
            terminals: summary.terminals,
            needs_input: summary.needs_input,
        })
    }
}
