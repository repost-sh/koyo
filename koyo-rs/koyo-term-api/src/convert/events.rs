//! What a session hears: its welcome and its terminals' events.

use std::path::PathBuf;

use koyo_proto::term::v1 as pb;

use super::records::status;
use super::{Invalid, required, text};
use crate::event::{ControlChange, Event, EventKind};
use crate::log::LogKind;
use crate::protocol::Welcome;
use crate::terminal::Handle;

impl From<&Welcome> for pb::Welcome {
    fn from(welcome: &Welcome) -> Self {
        pb::Welcome {
            session: welcome.session.clone(),
            actor: Some((&welcome.actor).into()),
            release: welcome.release.clone(),
            daemon_version: welcome.daemon_version,
        }
    }
}

impl From<&Welcome> for pb::WatchResponse {
    fn from(welcome: &Welcome) -> Self {
        pb::WatchResponse {
            kind: Some(pb::watch_response::Kind::Welcome(welcome.into())),
        }
    }
}

impl From<&Event> for pb::WatchResponse {
    fn from(event: &Event) -> Self {
        pb::WatchResponse {
            kind: Some(pb::watch_response::Kind::Event(event.into())),
        }
    }
}

impl TryFrom<pb::Welcome> for Welcome {
    type Error = Invalid;

    fn try_from(welcome: pb::Welcome) -> Result<Self, Invalid> {
        Ok(Welcome {
            session: welcome.session,
            actor: required(welcome.actor, "actor")?.into(),
            release: welcome.release,
            daemon_version: welcome.daemon_version,
        })
    }
}

impl From<LogKind> for pb::LogKind {
    fn from(kind: LogKind) -> Self {
        match kind {
            LogKind::Activity => pb::LogKind::Activity,
            LogKind::Commands => pb::LogKind::Commands,
            LogKind::Screenshots => pb::LogKind::Screenshots,
        }
    }
}

/// A log as the wire numbers it.
pub fn log_kind(number: i32) -> Result<LogKind, Invalid> {
    match pb::LogKind::try_from(number) {
        Ok(pb::LogKind::Activity) => Ok(LogKind::Activity),
        Ok(pb::LogKind::Commands) => Ok(LogKind::Commands),
        Ok(pb::LogKind::Screenshots) => Ok(LogKind::Screenshots),
        Ok(pb::LogKind::Unspecified) | Err(_) => Err(Invalid(format!("no log {number}"))),
    }
}

impl From<&ControlChange> for pb::ControlChange {
    fn from(change: &ControlChange) -> Self {
        use pb::control_change::Kind;
        let kind = match change {
            ControlChange::Claimed { by } => Kind::Claimed(by.into()),
            ControlChange::Released { by } => Kind::Released(by.into()),
            ControlChange::Taken { by, from, reason } => Kind::Taken(pb::Taken {
                by: Some(by.into()),
                from: Some(from.into()),
                reason: reason.clone(),
            }),
            ControlChange::HumanTook { by } => Kind::HumanTook(by.into()),
            ControlChange::HumanReleased { by } => Kind::HumanReleased(by.into()),
            ControlChange::Expired { was } => Kind::Expired(was.into()),
        };
        pb::ControlChange { kind: Some(kind) }
    }
}

impl TryFrom<pb::ControlChange> for ControlChange {
    type Error = Invalid;

    fn try_from(change: pb::ControlChange) -> Result<Self, Invalid> {
        use pb::control_change::Kind;
        Ok(match required(change.kind, "change")? {
            Kind::Claimed(by) => ControlChange::Claimed { by: by.into() },
            Kind::Released(by) => ControlChange::Released { by: by.into() },
            Kind::Taken(taken) => ControlChange::Taken {
                by: required(taken.by, "by")?.into(),
                from: required(taken.from, "from")?.into(),
                reason: taken.reason,
            },
            Kind::HumanTook(by) => ControlChange::HumanTook { by: by.into() },
            Kind::HumanReleased(by) => ControlChange::HumanReleased { by: by.into() },
            Kind::Expired(was) => ControlChange::Expired { was: was.into() },
        })
    }
}

impl From<&Event> for pb::Event {
    fn from(event: &Event) -> Self {
        use pb::event::Kind;
        let kind = match &event.kind {
            EventKind::Opened { terminal } => Kind::Opened(terminal.as_ref().into()),
            EventKind::Renamed {
                name,
                title,
                labels,
            } => Kind::Renamed(pb::Renamed {
                name: name.clone(),
                title: title.clone(),
                labels: labels.iter().cloned().collect(),
            }),
            EventKind::Closed => Kind::Closed(pb::Closed {}),
            EventKind::Spawned { pid, incarnation } => Kind::Spawned(pb::Spawned {
                pid: *pid,
                incarnation: *incarnation,
            }),
            EventKind::Exited { exit } => Kind::Exited((*exit).into()),
            EventKind::Title { title } => Kind::Title(title.clone()),
            EventKind::Cwd {
                cwd,
                outside_worktree,
            } => Kind::Cwd(pb::Cwd {
                cwd: text(cwd),
                outside_worktree: *outside_worktree,
            }),
            EventKind::Status {
                status,
                reason,
                progress,
            } => Kind::Status(pb::StatusChanged {
                status: pb::Status::from(*status).into(),
                reason: reason.clone(),
                progress: progress.map(Into::into),
            }),
            EventKind::Control { change, control } => Kind::Control(pb::ControlChanged {
                change: Some(change.into()),
                control: Some(control.into()),
            }),
            EventKind::Size { size, pinned, lead } => Kind::Resized(pb::Resized {
                size: Some((*size).into()),
                pinned: pinned.as_ref().map(Into::into),
                lead: lead.as_ref().map(Into::into),
            }),
            EventKind::Notification { title, body } => Kind::Notification(pb::Notification {
                title: title.clone(),
                body: body.clone(),
            }),
            EventKind::Bell => Kind::Bell(pb::Bell {}),
            EventKind::Logged { log, end } => Kind::Logged(pb::Logged {
                log: pb::LogKind::from(*log).into(),
                end: *end,
            }),
        };
        pb::Event {
            handle: event.handle.0.clone(),
            kind: Some(kind),
        }
    }
}

impl TryFrom<pb::Event> for Event {
    type Error = Invalid;

    fn try_from(event: pb::Event) -> Result<Self, Invalid> {
        use pb::event::Kind;
        let kind = match required(event.kind, "event")? {
            Kind::Opened(terminal) => EventKind::Opened {
                terminal: Box::new(terminal.try_into()?),
            },
            Kind::Renamed(renamed) => EventKind::Renamed {
                name: renamed.name,
                title: renamed.title,
                labels: renamed.labels.into_iter().collect(),
            },
            Kind::Closed(_) => EventKind::Closed,
            Kind::Spawned(spawned) => EventKind::Spawned {
                pid: spawned.pid,
                incarnation: spawned.incarnation,
            },
            Kind::Exited(exit) => EventKind::Exited { exit: exit.into() },
            Kind::Title(title) => EventKind::Title { title },
            Kind::Cwd(cwd) => EventKind::Cwd {
                cwd: PathBuf::from(cwd.cwd),
                outside_worktree: cwd.outside_worktree,
            },
            Kind::Status(changed) => EventKind::Status {
                status: status(changed.status),
                reason: changed.reason,
                progress: changed.progress.map(Into::into),
            },
            Kind::Control(changed) => EventKind::Control {
                change: required(changed.change, "change")?.try_into()?,
                control: required(changed.control, "control")?.try_into()?,
            },
            Kind::Resized(resized) => EventKind::Size {
                size: required(resized.size, "size")?.try_into()?,
                pinned: resized.pinned.map(TryInto::try_into).transpose()?,
                lead: resized.lead.map(Into::into),
            },
            Kind::Notification(notification) => EventKind::Notification {
                title: notification.title,
                body: notification.body,
            },
            Kind::Bell(_) => EventKind::Bell,
            Kind::Logged(logged) => EventKind::Logged {
                log: log_kind(logged.log)?,
                end: logged.end,
            },
        };
        Ok(Event {
            handle: Handle(event.handle),
            kind,
        })
    }
}
