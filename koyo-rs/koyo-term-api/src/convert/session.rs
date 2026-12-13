//! A session's opening and its theme.

use std::path::PathBuf;

use koyo_proto::term::v1 as pb;

use super::{Invalid, text};
use crate::protocol::{ClientKind, Hello};
use crate::theme::Theme;

impl From<Theme> for pb::Theme {
    fn from(theme: Theme) -> Self {
        let rgb = |[r, g, b]: [u8; 3]| u32::from_be_bytes([0, r, g, b]);
        pb::Theme {
            foreground: rgb(theme.foreground),
            background: rgb(theme.background),
            dark: theme.dark,
        }
    }
}

impl From<pb::Theme> for Theme {
    fn from(theme: pb::Theme) -> Self {
        let rgb = |number: u32| {
            let [_, r, g, b] = number.to_be_bytes();
            [r, g, b]
        };
        Theme {
            foreground: rgb(theme.foreground),
            background: rgb(theme.background),
            dark: theme.dark,
        }
    }
}

impl From<&Hello> for pb::WatchRequest {
    fn from(hello: &Hello) -> Self {
        let kind = match hello.kind {
            ClientKind::App => pb::ClientKind::App,
            ClientKind::Relay => pb::ClientKind::Relay,
            ClientKind::Mobile => pb::ClientKind::Mobile,
            ClientKind::Cli => pb::ClientKind::Cli,
            ClientKind::Koyo => pb::ClientKind::Koyo,
        };
        pb::WatchRequest {
            kind: kind.into(),
            name: hello.name.clone(),
            release: hello.release.clone(),
            pid: hello.pid,
            agent_session: hello.agent_session.clone(),
            cwd: hello.cwd.as_deref().map(text),
            answers_queries: hello.answers_queries,
            snapshot_format: hello.snapshot_format.clone(),
        }
    }
}

impl TryFrom<pb::WatchRequest> for Hello {
    type Error = Invalid;

    fn try_from(watch: pb::WatchRequest) -> Result<Self, Invalid> {
        let kind = match pb::ClientKind::try_from(watch.kind) {
            Ok(pb::ClientKind::App) => ClientKind::App,
            Ok(pb::ClientKind::Relay) => ClientKind::Relay,
            Ok(pb::ClientKind::Mobile) => ClientKind::Mobile,
            Ok(pb::ClientKind::Cli) => ClientKind::Cli,
            Ok(pb::ClientKind::Koyo) => ClientKind::Koyo,
            Ok(pb::ClientKind::Unspecified) | Err(_) => {
                return Err(Invalid(format!("no client kind {}", watch.kind)));
            }
        };
        Ok(Hello {
            kind,
            name: watch.name,
            release: watch.release,
            pid: watch.pid,
            agent_session: watch.agent_session,
            cwd: watch.cwd.map(PathBuf::from),
            answers_queries: watch.answers_queries,
            snapshot_format: watch.snapshot_format,
        })
    }
}
