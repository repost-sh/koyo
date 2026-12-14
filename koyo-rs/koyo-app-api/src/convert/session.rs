//! Who calls and what the app welcomes it with; and how terminals look, as the terminals' own
//! theme says it, once for the dark appearance and once for the light.

use koyo_proto::app::v1 as pb;
use koyo_proto::term::v1 as term;
use koyo_rpc::call::{Invalid, required};

use crate::convert::{enumerated, given};
use crate::session::{ClientInfo, Introduction, Look, TerminalColors, Welcome};

impl From<Introduction> for pb::OpenSessionRequest {
    fn from(value: Introduction) -> Self {
        pb::OpenSessionRequest {
            client: Some(pb::ClientInfo {
                name: value.client.name,
                version: value.client.version,
            }),
            terminal: value.terminal.unwrap_or_default(),
            chat: value.chat.unwrap_or_default(),
            worktree: value.worktree.unwrap_or_default(),
            cwd: value.cwd.unwrap_or_default(),
            pid: value.pid,
        }
    }
}

impl TryFrom<pb::OpenSessionRequest> for Introduction {
    type Error = Invalid;

    fn try_from(value: pb::OpenSessionRequest) -> Result<Self, Invalid> {
        let client = required(value.client, "who calls")?;
        Ok(Introduction {
            client: ClientInfo {
                name: client.name,
                version: client.version,
            },
            terminal: given(value.terminal),
            chat: given(value.chat),
            worktree: given(value.worktree),
            cwd: given(value.cwd),
            pid: value.pid,
        })
    }
}

impl From<Welcome> for pb::Welcome {
    fn from(value: Welcome) -> Self {
        pb::Welcome {
            session: value.session,
            grant: (value.grant.into_iter())
                .map(|scope| i32::from(pb::Scope::from(scope)))
                .collect(),
        }
    }
}

impl TryFrom<pb::Welcome> for Welcome {
    type Error = Invalid;

    fn try_from(value: pb::Welcome) -> Result<Self, Invalid> {
        Ok(Welcome {
            session: value.session,
            grant: (value.grant.into_iter())
                .map(|scope| enumerated::<pb::Scope, _>(scope, "a scope granted"))
                .collect::<Result<_, _>>()?,
        })
    }
}

/// `colors` as the terminals' theme, dark or not.
fn theme(colors: TerminalColors, dark: bool) -> term::Theme {
    term::Theme {
        foreground: colors.foreground,
        background: colors.background,
        dark,
    }
}

impl From<Look> for pb::FollowLookResponse {
    fn from(value: Look) -> Self {
        pb::FollowLookResponse {
            look: Some(pb::Look {
                dark: Some(theme(value.dark, true)),
                light: Some(theme(value.light, false)),
            }),
        }
    }
}

/// The colours of `theme`, a look's for one appearance.
fn colors(theme: term::Theme) -> TerminalColors {
    TerminalColors {
        foreground: theme.foreground,
        background: theme.background,
    }
}

impl TryFrom<pb::FollowLookResponse> for Look {
    type Error = Invalid;

    fn try_from(value: pb::FollowLookResponse) -> Result<Self, Invalid> {
        let look = required(value.look, "the look")?;
        Ok(Look {
            dark: colors(required(look.dark, "the dark appearance's look")?),
            light: colors(required(look.light, "the light appearance's look")?),
        })
    }
}
