//! The chats that run in a provider's own CLI, in one of Koyo's terminals (`docs/chat.md`):
//! what the host says starts one, what the CLI reports of itself through `koyo cli-chat`, and
//! how lists show one, as `koyo-js/koyo-agent-host/src/protocol/cli.ts` has them. The host
//! alone knows a CLI's flags and what its hooks say; these only carry them.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::ids::CliChatId;
use super::model::{Beside, Effort, Mode};

/// What the person chose for one provider's own CLI, from any of their devices
/// (`SetPreferences`). Each `None` leaves the choice to the CLI, but `mode`, which then follows
/// `Preferences::default_mode`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct CliPreferences {
    pub model: Option<String>,
    pub effort: Option<Effort>,
    pub mode: Option<Mode>,
}

/// How the machine runs one provider's own CLI, as its `machine.json` says (`docs/remote.md`
/// 6.5): `arguments` go after Koyo's own, so a flag of the person's wins where the CLI takes one
/// value; `environment` goes over the login shell's.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct CliMachine {
    pub arguments: Vec<String>,
    pub environment: BTreeMap<String, String>,
}

/// Whether Koyo is set up in a CLI that takes Koyo's tools and instructions only from what's
/// installed in it (`SetUpCli`): a chat in it has them once it's done.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Setup {
    Needed,
    Done,
}

/// How a provider's chats run in its own CLI under Koyo's settings as they are. A new chat
/// starts `program` with `adds`, Koyo's own arguments, then `arguments`, what the person's
/// settings come to as they'd type them: their permissions, model and effort in the CLI's own
/// words, then their own arguments. `instructions` is what Koyo adds to the CLI's own
/// instructions, whether its instructions are on or off, `None` when Koyo has none for it or
/// isn't set up in it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CliStatus {
    pub program: String,
    pub adds: Vec<String>,
    pub arguments: Vec<String>,
    /// `None` for a CLI that takes Koyo's tools and instructions for one chat, and so needs no
    /// setup.
    pub setup: Option<Setup>,
    pub instructions: Option<String>,
    /// Whether the CLI leads the title it gives its terminal with a mark of what it's doing,
    /// which a chat's tab leaves out: Koyo marks the tab.
    pub marks_title: bool,
    /// Whether it starts with the model, effort and permission mode Koyo's settings choose for
    /// it; one that takes none at launch has the person pick them in it.
    pub takes_choices: bool,
}

/// `SetUpCli`: sets Koyo up in a provider's own CLI, or takes it out again. What gives the
/// CLI's chats Koyo's tools and instructions is installed in the CLI itself, with the CLI's own
/// command, for every session of it, which then runs the host's own `koyo`. Asked by the
/// person, in Settings.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SetupParams {
    pub provider: String,
    pub on: bool,
}

/// `LaunchCliChat`: asked by `koyo cli-chat run` each time the chat's terminal starts its process.
/// The CLI runs the host's own `koyo` again to report.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LaunchParams {
    pub provider: String,
    pub chat: CliChatId,
    pub cwd: String,
}

/// What starts a chat's CLI, or why nothing does, in words for the person.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum Launch {
    Ready {
        program: String,
        args: Vec<String>,
        /// The environment the CLI starts in, under what its terminal sets.
        env: BTreeMap<String, String>,
    },
    Refused {
        message: String,
    },
}

/// `ReportCliChat`: what a chat's CLI said of itself, passed on as it came: the name of the hook
/// or command that ran, and what the CLI gave it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReportParams {
    pub provider: String,
    pub chat: CliChatId,
    pub event: String,
    pub payload: Value,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reported {
    /// What the reporter prints for the CLI to read.
    pub output: String,
}

/// `AskCliChat`: what the person asked the chat as they opened it, before its CLI starts, which
/// then starts with it as its first message, once.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AskParams {
    pub chat: CliChatId,
    pub text: String,
}

/// A CLI chat's pane came to show it (`OpenCliChat`), which with the chats its windows have open
/// says which window acts for each chat: `resume` when it's shown again as the connection comes
/// back or the window is restored at launch, which is no act on it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CliOpenParams {
    pub chat: CliChatId,
    pub resume: bool,
}

/// `ForgetCliChat`: the chat can't come back, so the host forgets which conversation it was in.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForgetParams {
    pub chat: CliChatId,
}

/// What a CLI chat is doing, as its CLI last reported.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CliChatState {
    Idle,
    /// A turn is at work.
    Working,
    /// Its CLI waits on the person.
    NeedsYou,
    /// Its CLI said goodbye.
    Ended,
}

/// A CLI chat as lists show it, as a follow of the chats tells it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CliChatSummary {
    pub chat: CliChatId,
    pub provider: String,
    pub state: CliChatState,
    /// The conversation's title, when the CLI says one.
    pub title: Option<String>,
    /// How its last reply opens.
    pub said: Option<String>,
    /// What its CLI runs beside its turn, and goes on from as each ends.
    pub beside: Beside,
}
