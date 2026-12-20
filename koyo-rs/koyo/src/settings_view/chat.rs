//! The Chat settings page: what an agent may do and how hard it works in a new chat, the
//! agents and how each one's chats start (`chat_agents`), what Koyo adds to a chat, how wide a
//! chat is, whether its prompts float, what its composer shows while it works, whether its
//! agent keeps a plan of its task, and how much of its work shows, its verbosity.

use gpui_kit::{App, ParentElement as _, SharedString, Styled as _, div};
use koyo_agent::model::Effort;
use koyo_agent::words::effort_label;
use koyo_agent::harness::Harness;
use koyo_agent::verbosity::Step;

use super::chat_agents;
use super::components::{MenuButton, SettingRow, SettingsSection};
use super::details::DetailRow;
use super::native_slider::NativeSlider;
use super::native_switch::NativeSwitch;
use super::ticked_slider::nearest;
use crate::providers;
use crate::settings::{
    self, chat_mode_label, chat_mode_menu, chat_verbosity_menu, chat_verbosity_step_menu,
    chat_verbosity_turns_menu,
};
use crate::theme;
use koyo_agent::methods::ProviderStatus;

/// The stops of the effort slider, one for each of [`Effort::ALL`].
const EFFORT_STOPS: [f32; 5] = [0., 1., 2., 3., 4.];

/// The Chat page, its agents as `agents` says they stand.
pub fn sections(agents: &[ProviderStatus], cx: &App) -> Vec<SettingsSection> {
    vec![
        new_chats(cx),
        chat_agents::section(agents, cx),
        koyo(agents, cx),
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

/// What Koyo adds to a chat: its tools, and its instructions, whose words for each agent
/// are folded under their switch, to read and not to change.
fn koyo(agents: &[ProviderStatus], cx: &App) -> SettingsSection {
    let p = theme::palette(cx);
    let gemini = settings::get(cx).gemini_enabled;
    let words = |title: String, words: Option<String>| {
        let text = div().text_xs().text_color(p.muted);
        words.map(|words| DetailRow::new(title).under(text.child(words)))
    };
    let said = (Harness::ALL.into_iter())
        .filter(|provider| providers::is_enabled(provider.word(), gemini))
        .flat_map(|provider| {
            let name = provider.name();
            let status = chat_agents::status(provider, agents);
            let hosted = status.and_then(|status| status.chat_view.as_ref()?.instructions.clone());
            let in_cli = status.and_then(|status| status.cli.as_ref()?.instructions.clone());
            [
                words(format!("In Koyo's chat on {name}"), hosted),
                words(format!("In {name}'s own CLI"), in_cli),
            ]
        })
        .flatten();
    SettingsSection::new("Koyo in chats")
        .row(
            SettingRow::new("Koyo tools")
                .description("Chats drive Koyo's window: worktrees, pages, terminals.")
                .control(NativeSwitch::new(
                    "koyo-tools",
                    |settings| settings.koyo_tools,
                    |settings, on| settings.koyo_tools = on,
                )),
        )
        .row(
            SettingRow::new("Koyo's instructions")
                .description(
                    "What Koyo adds to a chat's instructions. Add your own with \
                     --append-system-prompt in an agent's arguments.",
                )
                .control(NativeSwitch::new(
                    "chat-instructions",
                    |settings| settings.chat_instructions,
                    |settings, on| settings.chat_instructions = on,
                ))
                .details("koyo-instructions", said),
        )
}

fn new_chats(cx: &App) -> SettingsSection {
    let mode = settings::get(cx).chat_mode;
    SettingsSection::new("New chats")
        .row(
            SettingRow::new("Permissions")
                .description("What every agent may do without asking.")
                .control(MenuButton::new("chat-mode", chat_mode_label(mode), |cx| {
                    chat_mode_menu(settings::get(cx).chat_mode)
                })),
        )
        .row(
            SettingRow::new("Effort")
                .description("How hard an agent works in a new chat.")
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
            chat_verbosity_menu(settings::get(cx).chat_verbosity)
        }));
    let turns = SettingRow::new("Finished turns")
        .description("Whether a turn's work folds into one line once it's done.")
        .control(MenuButton::new(
            "chat-verbosity-turns",
            verbosity.turns_label(),
            |cx| chat_verbosity_turns_menu(settings::get(cx).chat_verbosity),
        ));
    let steps = Step::ALL.into_iter().map(|step| {
        let id = SharedString::from(format!("chat-verbosity-{step:?}"));
        SettingRow::new(step.label())
            .description(step.description())
            .control(MenuButton::new(
                id,
                step.says(verbosity.shows(step)),
                move |cx| chat_verbosity_step_menu(settings::get(cx).chat_verbosity, step),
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
                 it the hairline any floating card has.",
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
