//! A session's opening and its theme.

use std::path::PathBuf;

use koyo_proto::term::v1 as pb;

use super::{Invalid, text};
use crate::protocol::{ClientKind, Hello};
use crate::theme::{Colors, Theme};

impl From<Theme> for pb::Theme {
    fn from(Theme { colors, dark }: Theme) -> Self {
        pb::Theme {
            foreground: rgb(colors.foreground),
            background: rgb(colors.background),
            dark,
            cursor: rgb(colors.cursor),
            cursor_text: rgb(colors.cursor_text),
            selection_background: rgb(colors.selection_background),
            selection_foreground: rgb(colors.selection_foreground),
            palette: colors.palette.map(rgb).to_vec(),
            accent: rgb(colors.accent),
        }
    }
}

/// A theme as the wire says it, with the sixteen colours of its palette, no more and no fewer.
impl TryFrom<pb::Theme> for Theme {
    type Error = Invalid;

    fn try_from(theme: pb::Theme) -> Result<Self, Invalid> {
        let count = theme.palette.len();
        let palette: [u32; 16] = (theme.palette.try_into())
            .map_err(|_said: Vec<u32>| Invalid(format!("a theme's palette of {count} colours, not 16")))?;
        Ok(Theme {
            colors: Colors {
                background: from_rgb(theme.background),
                foreground: from_rgb(theme.foreground),
                cursor: from_rgb(theme.cursor),
                cursor_text: from_rgb(theme.cursor_text),
                selection_background: from_rgb(theme.selection_background),
                selection_foreground: from_rgb(theme.selection_foreground),
                accent: from_rgb(theme.accent),
                palette: palette.map(from_rgb),
            },
            dark: theme.dark,
        })
    }
}

/// `[r, g, b]` as the wire says a colour: 0xRRGGBB.
fn rgb([r, g, b]: [u8; 3]) -> u32 {
    u32::from_be_bytes([0, r, g, b])
}

/// 0xRRGGBB as `[r, g, b]`.
fn from_rgb(number: u32) -> [u8; 3] {
    let [_, r, g, b] = number.to_be_bytes();
    [r, g, b]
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
