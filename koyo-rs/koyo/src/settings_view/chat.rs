//! The Chat settings page: what chats run on and whether they have Koyo's tools, what an agent
//! may do and how hard it works in a new chat, how wide a chat is, whether its prompts float, what
//! its composer shows while it works, whether its agent keeps a plan of its task, and how much of
//! its work shows, its verbosity.

use std::path::Path;

use gpui_kit::component::native_menu::NativeMenu;
use gpui_kit::{Action, App, SharedString, Window};
use koyo_agent::protocol::model::Effort;
use koyo_agent::words::effort_label;

use super::components::{MenuButton, SettingRow, SettingsSection};
use super::field_dialog::{self, Field};
use super::native_slider::NativeSlider;
use super::native_switch::NativeSwitch;
use super::ticked_slider::nearest;
use crate::projects::display_path;
use crate::providers::{self, KnownProvider};
use crate::settings::{
    self, ClearProviderPath, Step, antigravity_auth_label, antigravity_auth_menu, chat_mode_label,
    chat_mode_menu, default_chat_provider_menu, provider_path, provider_path_mut,
};

/// Opens the dialog that sets a custom binary path for a built-in provider.
#[derive(Clone, Debug, PartialEq, Action)]
#[action(namespace = settings, no_json)]
pub struct EditProviderPath(pub KnownProvider);

/// The stops of the effort slider, one for each of [`Effort::ALL`].
const EFFORT_STOPS: [f32; 5] = [0., 1., 2., 3., 4.];

pub fn sections(cx: &App) -> Vec<SettingsSection> {
    vec![
        providers(cx),
        new_chats(cx),
        layout(cx),
        composer(cx),
        progress(),
        verbosity(cx),
    ]
}

fn effort_stop(effort: Effort) -> f32 {
    let mut stops = Effort::ALL.into_iter().zip(EFFORT_STOPS);
    stops
        .find(|(of, _)| *of == effort)
        .map_or(0., |(_, stop)| stop)
}

fn effort_at(stop: f32) -> Effort {
    Effort::ALL
        .get(nearest(&EFFORT_STOPS, stop))
        .copied()
        .unwrap_or(Effort::Xhigh)
}

struct PathFieldSpec {
    ids: [&'static str; 2],
    note: &'static str,
    placeholder: &'static str,
    save: fn(&str, &mut App) -> Result<(), SharedString>,
}

/// Asks where `provider`'s CLI program is. Saving it empty leaves discovery to Koyo.
pub fn edit_provider_path(provider: KnownProvider, window: &mut Window, cx: &mut App) {
    let spec = match provider {
        KnownProvider::Claude => PathFieldSpec {
            ids: ["claude-path-cancel", "claude-path-save"],
            note: "The program chats run on. Leave it empty for Koyo to look for it.",
            placeholder: "e.g. /opt/homebrew/bin/claude",
            save: |value, cx| save_path(value, KnownProvider::Claude, cx),
        },
        KnownProvider::Antigravity => PathFieldSpec {
            ids: ["agy-path-cancel", "agy-path-save"],
            note: "The `agy` program chats run on. Leave it empty for Koyo to look for it.",
            placeholder: "e.g. ~/.local/bin/agy",
            save: |value, cx| save_path(value, KnownProvider::Antigravity, cx),
        },
        KnownProvider::Gemini => PathFieldSpec {
            ids: ["gemini-path-cancel", "gemini-path-save"],
            note: "The `gemini` program chats run on. Leave it empty for Koyo to look for it.",
            placeholder: "e.g. /opt/homebrew/bin/gemini",
            save: |value, cx| save_path(value, KnownProvider::Gemini, cx),
        },
    };
    let field = Field {
        ids: spec.ids,
        title: provider.display_name(),
        note: spec.note.into(),
        placeholder: Some(spec.placeholder),
        value: provider_path(settings::get(cx), provider)
            .unwrap_or_default()
            .to_owned(),
        save: spec.save,
    };
    field_dialog::open(field, window, cx);
}

fn save_path(value: &str, provider: KnownProvider, cx: &mut App) -> Result<(), SharedString> {
    let path = (!value.is_empty()).then(|| value.to_owned());
    if path
        .as_deref()
        .is_some_and(|path| !Path::new(path).is_file())
    {
        return Err("There's no such file.".into());
    }
    settings::update(cx, |settings| *provider_path_mut(settings, provider) = path);
    Ok(())
}

fn program_label(path: Option<&str>) -> SharedString {
    path.map_or_else(
        || "Found by Koyo".into(),
        |path| display_path(Path::new(path)).into(),
    )
}

fn program_menu(provider: KnownProvider, path: Option<&str>) -> NativeMenu {
    NativeMenu::new()
        .menu_with_check(
            "Found by Koyo",
            path.is_none(),
            Box::new(ClearProviderPath(provider)),
        )
        .menu_with_check(
            "Custom…",
            path.is_some(),
            Box::new(EditProviderPath(provider)),
        )
}

fn program_row(
    id: &'static str,
    title: &'static str,
    description: &'static str,
    provider: KnownProvider,
    current: &settings::Settings,
) -> SettingRow {
    SettingRow::new(title)
        .description(description)
        .control(MenuButton::new(
            id,
            program_label(provider_path(current, provider)),
            move |cx| program_menu(provider, provider_path(settings::get(cx), provider)),
        ))
}

fn providers(cx: &App) -> SettingsSection {
    let current = settings::get(cx);
    let mut section = SettingsSection::new("Providers")
        .row(
            SettingRow::new("Default provider")
                .description(
                    "Which harness new chats start on. You can still pick any installed provider \
                     from the model menu before sending the first message.",
                )
                .control(MenuButton::new(
                    "default-chat-provider",
                    providers::display_name(&current.default_chat_provider),
                    |cx| {
                        let s = settings::get(cx);
                        default_chat_provider_menu(&s.default_chat_provider, s.gemini_enabled)
                    },
                )),
        )
        .row(program_row(
            "claude-path",
            KnownProvider::Claude.display_name(),
            "Where the `claude` CLI is. Koyo looks on your shell's PATH and standard install \
             locations.",
            KnownProvider::Claude,
            current,
        ))
        .row(program_row(
            "antigravity-path",
            KnownProvider::Antigravity.display_name(),
            "Where the `agy` CLI is (`agy acp`). Supports Free, Google AI Plus/Pro/Ultra, Gemini \
             Enterprise, and API key sign-in.",
            KnownProvider::Antigravity,
            current,
        ))
        .row(
            SettingRow::new("Antigravity sign-in")
                .description(
                    "Default authentication method for isolated Antigravity profiles added in \
                     Settings → Accounts.",
                )
                .control(MenuButton::new(
                    "antigravity-auth-method",
                    antigravity_auth_label(current.antigravity_auth_method),
                    |cx| antigravity_auth_menu(settings::get(cx).antigravity_auth_method),
                )),
        )
        .row(
            SettingRow::new(KnownProvider::Gemini.display_name())
                .description(
                    "Show Gemini CLI (`gemini --acp`) in the model menu. Intended for Enterprise \
                     Gemini Code Assist or paid Gemini API keys; personal Google subscriptions \
                     should use Google Antigravity.",
                )
                .control(NativeSwitch::new(
                    "gemini-enabled",
                    |settings| settings.gemini_enabled,
                    |settings, on| settings.gemini_enabled = on,
                )),
        );
    if current.gemini_enabled {
        section = section.row(program_row(
            "gemini-path",
            "Gemini CLI program",
            "Where the `gemini` CLI is when not discovered on your shell's PATH.",
            KnownProvider::Gemini,
            current,
        ));
    }
    section.row(
        SettingRow::new("Koyo tools")
            .description(
                "Chats work in Koyo with its own tools: they make worktrees, open pages in \
                 its browser and run programs in its terminals, where you see them. What a \
                 tool changes asks you first, as the chat's permissions say. Chats follow a \
                 change from the next time they start.",
            )
            .control(NativeSwitch::new(
                "koyo-tools",
                |settings| settings.koyo_tools,
                |settings, on| settings.koyo_tools = on,
            )),
    )
}

fn new_chats(cx: &App) -> SettingsSection {
    let mode = settings::get(cx).chat_mode;
    SettingsSection::new("New chats")
        .row(
            SettingRow::new("Permissions")
                .description("What the agent may do without asking, until a chat says otherwise.")
                .control(MenuButton::new("chat-mode", chat_mode_label(mode), |cx| {
                    chat_mode_menu(settings::get(cx).chat_mode)
                })),
        )
        .row(
            SettingRow::new("Effort")
                .description(
                    "How hard the agent works in a chat, until it's set to something else from the \
                 chat. A model that can't work that hard takes the nearest it can.",
                )
                .control(
                    NativeSlider::new(
                        "chat-effort",
                        &EFFORT_STOPS,
                        |settings| effort_stop(settings.chat_effort),
                        |settings, stop| settings.chat_effort = effort_at(stop),
                    )
                    .ends(effort_label(Effort::Low), effort_label(Effort::Max)),
                ),
        )
}

fn verbosity(cx: &App) -> SettingsSection {
    let verbosity = settings::get(cx).chat_verbosity;
    let preset = SettingRow::new("Verbosity")
        .description(
            "How much of the agent's work shows in a chat. Normal shows it as Claude Code does: \
             each change's diff, the end of what each command printed, the to-dos. What the agent \
             said always shows, and a click opens or closes any step.",
        )
        .control(MenuButton::new("chat-verbosity", verbosity.label(), |cx| {
            settings::get(cx).chat_verbosity.menu()
        }));
    let turns = SettingRow::new("Finished turns")
        .description("Whether a turn's work folds into one line once it's done.")
        .control(MenuButton::new(
            "chat-verbosity-turns",
            verbosity.turns_label(),
            |cx| settings::get(cx).chat_verbosity.turns_menu(),
        ));
    let steps = Step::ALL.into_iter().map(|step| {
        let id = SharedString::from(format!("chat-verbosity-{step:?}"));
        SettingRow::new(step.label())
            .description(step.description())
            .control(MenuButton::new(
                id,
                step.says(verbosity.shows(step)),
                move |cx| settings::get(cx).chat_verbosity.step_menu(step),
            ))
    });
    SettingsSection::new("Verbosity")
        .row(preset)
        .row(turns)
        .rows(steps)
}

fn layout(cx: &App) -> SettingsSection {
    let width = settings::get(cx).chat_width;
    SettingsSection::new("Layout")
        .row(
            SettingRow::new("Width")
                .description(
                    "How wide a chat's messages and work get: a column that reads easily, a wider \
                     one for code and diffs, or as wide as the pane. Right-click a chat to change \
                     this, its text size or its verbosity there.",
                )
                .control(MenuButton::new("chat-width", width.label(), |cx| {
                    settings::get(cx).chat_width.menu()
                })),
        )
        .row(
            SettingRow::new("Floating prompts")
                .description(
                    "Scrolling back up through what answers a prompt brings the prompt down at the \
                     top of the chat, cut to a few lines, as far as you scroll. Open it there to \
                     read it all, or go to it.",
                )
                .control(NativeSwitch::new(
                    "chat-floating-prompts",
                    |settings| settings.floating_prompts,
                    |settings, on| settings.floating_prompts = on,
                )),
        )
}

fn composer(cx: &App) -> SettingsSection {
    let activity = settings::get(cx).chat_activity;
    SettingsSection::new("Composer").row(
        SettingRow::new("While it works")
            .description(
                "How the composer's edge shows the agent or one of its subagents working: a subtle \
                 line going slowly round it, a clearer one, or the edge a little brighter, holding \
                 still, as a line does with Reduce motion on or Koyo in the background. Off leaves \
                 it as faint as any glass's.",
            )
            .control(MenuButton::new("chat-activity", activity.label(), |cx| {
                settings::get(cx).chat_activity.menu()
            })),
    )
}

fn progress() -> SettingsSection {
    SettingsSection::new("Progress").row(
        SettingRow::new("Task plan")
            .description(
                "The agent keeps a plan of its task, its phases and the steps each takes, and the \
                 chat's details card shows how far it has come. Off, the card stops showing it at \
                 once, and chats stop keeping one from the next time they start.",
            )
            .control(NativeSwitch::new(
                "chat-progress",
                |settings| settings.chat_progress,
                |settings, on| settings.chat_progress = on,
            )),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_effort_has_its_own_stop() {
        for effort in Effort::ALL {
            assert_eq!(effort_at(effort_stop(effort)), effort);
        }
    }
}
