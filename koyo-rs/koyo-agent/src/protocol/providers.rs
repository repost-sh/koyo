//! Provider status, capabilities and configuration shapes (`config.set`, `providers.status`),
//! mirrored from `koyo-js/koyo-agent-host/src/protocol/methods.ts`.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::cli::{CliConfig, CliStatus};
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

/// Koyo's settings for the agent host (`config.set`), which the host keeps, so one that a
/// chat's CLI starts with no app to tell it knows them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Config {
    pub claude_path: Option<String>,
    #[serde(default)]
    pub antigravity_path: Option<String>,
    #[serde(default)]
    pub antigravity_profile: Option<AntigravityProfileConfig>,
    #[serde(default)]
    pub gemini_path: Option<String>,
    #[serde(default)]
    pub opencode_path: Option<String>,
    pub default_mode: Option<Mode>,
    /// The app's own `koyo`, which a chat's session starts as its `koyo` MCP server
    /// (`koyo mcp`), so the chat drives Koyo; `None` while Koyo tools are off.
    pub koyo_tools: Option<String>,
    /// Whether a chat's agent keeps a plan with Koyo's progress tool, which the chat's details
    /// card shows (`docs/chat.md` 5.5).
    #[serde(default)]
    pub progress: bool,
    /// Whether Koyo adds its own instructions to a chat's, in Koyo's chat view and in a
    /// provider's own CLI alike; off, a chat has only its agent's and the person's.
    #[serde(default = "on")]
    pub instructions: bool,
    /// How each provider's own CLI starts, by provider; one not named starts as it comes.
    #[serde(default)]
    pub cli: BTreeMap<String, CliConfig>,
}

fn on() -> bool {
    true
}

impl Default for Config {
    /// Nothing set: every provider found where its installer put it, Koyo's tools and the
    /// progress tool off, and Koyo's instructions on, as they are until the person says.
    fn default() -> Self {
        Config {
            claude_path: None,
            antigravity_path: None,
            antigravity_profile: None,
            gemini_path: None,
            opencode_path: None,
            default_mode: None,
            koyo_tools: None,
            progress: false,
            instructions: true,
            cli: BTreeMap::new(),
        }
    }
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
