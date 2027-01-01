//! Provider status and capabilities (`ListProviders`), the person's preferences
//! (`SetPreferences`) and what the machine runs (`machine.json`), mirrored from
//! `koyo-js/koyo-agent-host/src/protocol/methods.ts` and `src/daemon/machine.ts`.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::cli::{CliMachine, CliPreferences, CliStatus};
use super::model::Mode;

/// How an isolated Antigravity profile authenticates with Google (`agy acp`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AntigravityAuthMethod {
    OauthPersonal,
    OauthBusiness,
    GeminiApiKey,
    AgentPlatform,
}

/// Non-secret configuration for an isolated Antigravity profile selected manually by the user.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AntigravityProfileConfig {
    pub id: String,
    pub dir: String,
    #[serde(default)]
    pub auth_method: Option<AntigravityAuthMethod>,
    #[serde(default)]
    pub gcp_project: Option<String>,
    #[serde(default)]
    pub gcp_location: Option<String>,
}

/// The person's preferences for the agents (`SetPreferences`), which any client of theirs may
/// set, the last one winning. The host keeps them, so one nobody has spoken to since starts with
/// the last; before any, it has the defaults.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Preferences {
    /// The mode a chat that names none runs in; `None` leaves it to the provider's settings.
    pub default_mode: Option<Mode>,
    /// Whether a chat's session has Koyo's tools: the host's own `koyo mcp` as an MCP server.
    pub koyo_tools: bool,
    /// Whether a chat's agent keeps a plan with Koyo's progress tool, which the chat's details
    /// card shows (`docs/chat.md` 5.5).
    pub progress: bool,
    /// Whether Koyo adds its own instructions to a chat's, in Koyo's chat view and in a
    /// provider's own CLI alike; off, a chat has only its agent's and the person's.
    pub instructions: bool,
    /// What the person chose for each provider's own CLI; one not named starts as it comes.
    pub cli: BTreeMap<String, CliPreferences>,
}

impl Default for Preferences {
    /// Nothing chosen: Koyo's tools and the progress tool off, and Koyo's instructions on, as
    /// they are until the person says.
    fn default() -> Self {
        Preferences {
            default_mode: None,
            koyo_tools: false,
            progress: false,
            instructions: true,
            cli: BTreeMap::new(),
        }
    }
}

/// What the machine runs, as the host's `machine.json` says (`docs/remote.md` 6.5): where each
/// agent's program is, `None` where its installer put it, the Antigravity profile in use, and how
/// each provider's own CLI starts. Only someone on the machine writes it, as a host never knows
/// which device calls; `ReloadMachine` has the host read it again.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Machine {
    pub claude_path: Option<String>,
    pub antigravity_path: Option<String>,
    pub antigravity_profile: Option<AntigravityProfileConfig>,
    pub antigravity_sandbox: bool,
    pub gemini_path: Option<String>,
    pub grok_path: Option<String>,
    pub opencode_path: Option<String>,
    pub cli: BTreeMap<String, CliMachine>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProviderState {
    Ready,
    Missing,
    SignedOut,
    Error,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Account {
    pub email: Option<String>,
    pub plan: Option<String>,
}

/// What a provider's conversations support, used by the app to enable or hide matching controls.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each capability is an independent feature flag reported by a provider"
)]
pub struct ProviderCapabilities {
    pub steer: bool,
    pub resume: bool,
    pub images: bool,
    pub compact: bool,
    pub plan: bool,
    pub rewind: bool,
    pub restore_files: bool,
    pub subagents: bool,
    #[serde(default)]
    pub fork: bool,
    #[serde(default)]
    pub multimodal: bool,
}

impl ProviderCapabilities {
    /// Every capability enabled: what a chat in Koyo's chat view assumes until its provider's
    /// status says.
    pub const fn all() -> Self {
        Self {
            steer: true,
            resume: true,
            images: true,
            compact: true,
            plan: true,
            rewind: true,
            restore_files: true,
            subagents: true,
            fork: false,
            multimodal: false,
        }
    }
}

/// How a provider's chats run in Koyo's chat view.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatViewStatus {
    pub capabilities: ProviderCapabilities,
    /// What Koyo adds to their instructions under Koyo's settings as they are, whether its
    /// instructions are on or off; `None` when it adds none.
    pub instructions: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderStatus {
    pub provider: String,
    #[serde(default)]
    pub name: String,
    pub state: ProviderState,
    pub executable: Option<String>,
    pub version: Option<String>,
    pub account: Option<Account>,
    pub message: Option<String>,
    #[serde(default)]
    pub auth_method: Option<String>,
    #[serde(default)]
    pub install_command: Option<String>,
    #[serde(default)]
    pub sign_in_command: Option<String>,
    /// How its chats run in Koyo's chat view; `None` for a provider whose chats run in its own
    /// CLI only.
    pub chat_view: Option<ChatViewStatus>,
    /// How its chats run in its own CLI; `None` while they can't.
    #[serde(default)]
    pub cli: Option<CliStatus>,
}
