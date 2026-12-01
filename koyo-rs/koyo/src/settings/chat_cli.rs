//! How a provider's chats run in its own CLI (`docs/chat.md`): whether they do, and how the
//! CLI starts. The agent host turns these into the CLI's own flags, after Koyo's.

use std::collections::BTreeMap;

use koyo_agent::protocol::cli::CliConfig;
use serde::{Deserialize, Serialize};

use super::Settings;

/// Where a provider's chats run.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Harness {
    /// In Koyo's chat view, run by the agent host.
    #[default]
    Koyo,
    /// In the provider's own CLI, in one of Koyo's terminals.
    Cli,
}

/// What the person set for one provider's chats: where they run, and how its own CLI starts
/// when they run in it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ChatCli {
    pub runs_in: Harness,
    #[serde(flatten)]
    pub cli: CliConfig,
}

impl Settings {
    /// Where `provider`'s chats run: in Koyo's chat view unless the person chose its CLI.
    pub fn chat_runs_in(&self, provider: &str) -> Harness {
        (self.chat_clis.get(provider)).map_or(Harness::Koyo, |chat| chat.runs_in)
    }

    /// How each provider's own CLI starts, as the agent host takes it.
    pub fn cli_configs(&self) -> BTreeMap<String, CliConfig> {
        (self.chat_clis.iter())
            .map(|(provider, chat)| (provider.clone(), chat.cli.clone()))
            .collect()
    }
}
