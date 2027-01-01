//! What lists show of the chats, how the providers stand, what one offers, and the person's
//! preferences, both ways.

use koyo_proto::chat::v1 as pb;
use koyo_rpc::call::Invalid;

use super::{Enum, number, said};
use crate::cli::{CliChatSummary, CliPreferences, CliStatus};
use crate::ids::{CliChatId, ThreadId, Time};
use crate::limits::{AccountLimits, LimitWindow};
use crate::methods::{Catalog, Command, Model, Preferences};
use crate::model::ThreadSummary;
use crate::providers::{Account, ChatViewStatus, ProviderCapabilities, ProviderStatus};

impl From<ThreadSummary> for pb::ThreadSummary {
    fn from(summary: ThreadSummary) -> Self {
        pb::ThreadSummary {
            id: summary.id.0,
            cwd: summary.cwd,
            title: summary.title,
            provider: summary.provider,
            model: summary.model,
            effort: number(summary.effort),
            fast: summary.fast,
            permission: number(summary.permission),
            plan: summary.plan,
            context_window: summary.context_window,
            status: summary.status.number(),
            needs: number(summary.needs),
            beside: Some(summary.beside.into()),
            queued: summary.queued,
            unread: summary.unread,
            tab_open: summary.tab_open,
            updated_at: summary.updated_at.0,
            brief: number(summary.brief),
            said: summary.said,
        }
    }
}

impl TryFrom<pb::ThreadSummary> for ThreadSummary {
    type Error = Invalid;

    fn try_from(wire: pb::ThreadSummary) -> Result<Self, Invalid> {
        Ok(ThreadSummary {
            id: ThreadId(wire.id),
            cwd: wire.cwd,
            title: wire.title,
            provider: wire.provider,
            model: wire.model,
            effort: Enum::of(wire.effort)?,
            fast: wire.fast,
            permission: Enum::of(wire.permission)?,
            plan: wire.plan,
            context_window: wire.context_window,
            brief: Enum::of(wire.brief)?,
            status: said(wire.status, "status")?,
            needs: Enum::of(wire.needs)?,
            beside: wire.beside.map(Into::into).unwrap_or_default(),
            queued: wire.queued,
            unread: wire.unread,
            tab_open: wire.tab_open,
            updated_at: Time(wire.updated_at),
            said: wire.said,
        })
    }
}

fn window(window: LimitWindow) -> pb::LimitWindow {
    pb::LimitWindow {
        utilization: window.utilization,
        resets_at: window.resets_at.0,
        status: number(window.status),
    }
}

fn of_window(wire: pb::LimitWindow) -> Result<LimitWindow, Invalid> {
    Ok(LimitWindow {
        utilization: wire.utilization,
        resets_at: Time(wire.resets_at),
        status: Enum::of(wire.status)?,
    })
}

impl From<AccountLimits> for pb::AccountLimits {
    fn from(limits: AccountLimits) -> Self {
        pb::AccountLimits {
            provider: limits.provider,
            account: limits.account,
            status: limits.status.number(),
            window: number(limits.window),
            utilization: limits.utilization,
            resets_at: limits.resets_at.map(|time| time.0),
            five_hour: limits.five_hour.map(window),
            seven_day: limits.seven_day.map(window),
        }
    }
}

impl TryFrom<pb::AccountLimits> for AccountLimits {
    type Error = Invalid;

    fn try_from(wire: pb::AccountLimits) -> Result<Self, Invalid> {
        Ok(AccountLimits {
            provider: wire.provider,
            account: wire.account,
            status: said(wire.status, "status")?,
            window: Enum::of(wire.window)?,
            utilization: wire.utilization,
            resets_at: wire.resets_at.map(Time),
            five_hour: wire.five_hour.map(of_window).transpose()?,
            seven_day: wire.seven_day.map(of_window).transpose()?,
        })
    }
}

impl From<CliChatSummary> for pb::CliChatSummary {
    fn from(summary: CliChatSummary) -> Self {
        pb::CliChatSummary {
            chat: summary.chat.0,
            provider: summary.provider,
            state: summary.state.number(),
            title: summary.title,
            said: summary.said,
            beside: Some(summary.beside.into()),
        }
    }
}

impl TryFrom<pb::CliChatSummary> for CliChatSummary {
    type Error = Invalid;

    fn try_from(wire: pb::CliChatSummary) -> Result<Self, Invalid> {
        Ok(CliChatSummary {
            chat: CliChatId(wire.chat),
            provider: wire.provider,
            state: said(wire.state, "state")?,
            title: wire.title,
            said: wire.said,
            beside: wire.beside.map(Into::into).unwrap_or_default(),
        })
    }
}

fn capabilities(wire: pb::ProviderCapabilities) -> ProviderCapabilities {
    ProviderCapabilities {
        steer: wire.steer,
        resume: wire.resume,
        images: wire.images,
        compact: wire.compact,
        plan: wire.plan,
        rewind: wire.rewind,
        restore_files: wire.restore_files,
        subagents: wire.subagents,
        fork: wire.fork,
        multimodal: wire.multimodal,
    }
}

fn cli_status(status: CliStatus) -> pb::CliStatus {
    pb::CliStatus {
        program: status.program,
        adds: status.adds,
        arguments: status.arguments,
        setup: number(status.setup),
        instructions: status.instructions,
        takes_choices: status.takes_choices,
    }
}

fn of_cli_status(wire: pb::CliStatus) -> Result<CliStatus, Invalid> {
    Ok(CliStatus {
        program: wire.program,
        adds: wire.adds,
        arguments: wire.arguments,
        setup: Enum::of(wire.setup)?,
        instructions: wire.instructions,
        takes_choices: wire.takes_choices,
    })
}

impl From<ProviderStatus> for pb::ProviderStatus {
    fn from(status: ProviderStatus) -> Self {
        pb::ProviderStatus {
            provider: status.provider,
            name: status.name,
            state: status.state.number(),
            executable: status.executable,
            version: status.version,
            account: status.account.map(|account| pb::Account {
                email: account.email,
                plan: account.plan,
            }),
            message: status.message,
            auth_method: status.auth_method,
            install_command: status.install_command,
            sign_in_command: status.sign_in_command,
            chat_view: status.chat_view.map(|view| {
                let capabilities = view.capabilities;
                pb::ChatViewStatus {
                    capabilities: Some(pb::ProviderCapabilities {
                        steer: capabilities.steer,
                        resume: capabilities.resume,
                        images: capabilities.images,
                        compact: capabilities.compact,
                        plan: capabilities.plan,
                        rewind: capabilities.rewind,
                        restore_files: capabilities.restore_files,
                        subagents: capabilities.subagents,
                        fork: capabilities.fork,
                        multimodal: capabilities.multimodal,
                    }),
                    instructions: view.instructions,
                }
            }),
            cli: status.cli.map(cli_status),
        }
    }
}

impl TryFrom<pb::ProviderStatus> for ProviderStatus {
    type Error = Invalid;

    fn try_from(wire: pb::ProviderStatus) -> Result<Self, Invalid> {
        Ok(ProviderStatus {
            provider: wire.provider,
            name: wire.name,
            state: said(wire.state, "state")?,
            executable: wire.executable,
            version: wire.version,
            account: wire.account.map(|account| Account {
                email: account.email,
                plan: account.plan,
            }),
            message: wire.message,
            auth_method: wire.auth_method,
            install_command: wire.install_command,
            sign_in_command: wire.sign_in_command,
            chat_view: wire.chat_view.map(|view| ChatViewStatus {
                capabilities: view.capabilities.map(capabilities).unwrap_or_default(),
                instructions: view.instructions,
            }),
            cli: wire.cli.map(of_cli_status).transpose()?,
        })
    }
}

impl From<Catalog> for pb::Catalog {
    fn from(catalog: Catalog) -> Self {
        pb::Catalog {
            models: (catalog.models.into_iter())
                .map(|model| pb::Model {
                    id: model.id,
                    name: model.name,
                    label: model.label,
                    runs: model.runs,
                    efforts: model.efforts.into_iter().map(Enum::number).collect(),
                    fast: model.fast,
                    auto: model.auto,
                    context_windows: model.context_windows,
                })
                .collect(),
            commands: (catalog.commands.into_iter())
                .map(|command| pb::Command {
                    name: command.name,
                    description: command.description,
                    argument_hint: command.argument_hint,
                })
                .collect(),
            default_mode: number(catalog.default_mode),
            default_model: catalog.default_model,
        }
    }
}

impl TryFrom<pb::Catalog> for Catalog {
    type Error = Invalid;

    fn try_from(wire: pb::Catalog) -> Result<Self, Invalid> {
        let model = |model: pb::Model| -> Result<Model, Invalid> {
            Ok(Model {
                id: model.id,
                name: model.name,
                label: model.label,
                runs: model.runs,
                efforts: (model.efforts.into_iter())
                    .map(|effort| said(effort, "effort"))
                    .collect::<Result<_, _>>()?,
                fast: model.fast,
                auto: model.auto,
                context_windows: model.context_windows,
            })
        };
        Ok(Catalog {
            models: wire
                .models
                .into_iter()
                .map(model)
                .collect::<Result<_, _>>()?,
            commands: (wire.commands.into_iter())
                .map(|command| Command {
                    name: command.name,
                    description: command.description,
                    argument_hint: command.argument_hint,
                })
                .collect(),
            default_mode: Enum::of(wire.default_mode)?,
            default_model: wire.default_model,
        })
    }
}

impl From<Preferences> for pb::Preferences {
    fn from(preferences: Preferences) -> Self {
        pb::Preferences {
            default_mode: number(preferences.default_mode),
            koyo_tools: preferences.koyo_tools,
            progress: preferences.progress,
            instructions: preferences.instructions,
            cli: (preferences.cli.into_iter())
                .map(|(provider, cli)| {
                    let wire = pb::CliPreferences {
                        model: cli.model,
                        effort: number(cli.effort),
                        mode: number(cli.mode),
                    };
                    (provider, wire)
                })
                .collect(),
        }
    }
}

impl TryFrom<pb::Preferences> for Preferences {
    type Error = Invalid;

    fn try_from(wire: pb::Preferences) -> Result<Self, Invalid> {
        let cli = |(provider, cli): (String, pb::CliPreferences)| {
            let preferences = CliPreferences {
                model: cli.model,
                effort: Enum::of(cli.effort)?,
                mode: Enum::of(cli.mode)?,
            };
            Ok::<_, Invalid>((provider, preferences))
        };
        Ok(Preferences {
            default_mode: Enum::of(wire.default_mode)?,
            koyo_tools: wire.koyo_tools,
            progress: wire.progress,
            instructions: wire.instructions,
            cli: wire.cli.into_iter().map(cli).collect::<Result<_, _>>()?,
        })
    }
}
