//! `--visual-check-chat-providers`: off-screen check of the multi-provider UI surfaces saved under
//! `.artifacts/qa/chat-providers/`: multi-provider chat tabs and composer (Claude, Antigravity,
//! Gemini favicons + capability-gated footer), the grouped model dropdown in light and dark themes,
//! and Settings → Accounts (Google Antigravity accounts + `statusLine` toggle).

use std::path::PathBuf;

use gpui_kit::base::Root;
use gpui_kit::{
    Action, AnyView, AppContext as _, Context, IntoElement, ParentElement as _, Render, Styled as _,
    Window, div, hsla, px, size,
};
use koyo_agent::methods::{
    Catalog, ChatViewStatus, Model, ProviderCapabilities, ProviderState, ProviderStatus,
};
use koyo_agent::model::Effort;

use crate::chat::chosen::Settings;
use crate::chat::composer::model_menu::grouped_rows;
use crate::menu::{PADDING, preview_rows};
use crate::model::{Pane, Tab};
use crate::navigation::SettingsPage;
use crate::providers::{ANTIGRAVITY, CLAUDE, GEMINI};
use crate::settings;
use crate::theme::{self, UseDarkTheme, UseLightTheme};
use crate::visual::{Drawn, Result};

const OUT: &str = ".artifacts/qa/chat-providers";

struct MenuStage {
    rows: AnyView,
    width: gpui_kit::Pixels,
    height: gpui_kit::Pixels,
}

impl Render for MenuStage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = theme::palette(cx);
        let backdrop = if p.text.l > 0.5 {
            hsla(0.08, 0.2, 0.16, 1.)
        } else {
            hsla(0.1, 0.3, 0.86, 1.)
        };
        div()
            .size_full()
            .bg(backdrop)
            .p(px(16.))
            .child(
                div()
                    .w(self.width + px(2. * PADDING))
                    .h(self.height + px(2. * PADDING))
                    .p(px(PADDING))
                    .rounded(px(12.))
                    .bg(p.card)
                    .text_color(p.text)
                    .child(self.rows.clone()),
            )
    }
}

fn model(id: &str, name: &str, fast: bool) -> Model {
    Model {
        id: id.into(),
        name: name.into(),
        label: name.into(),
        runs: None,
        efforts: vec![Effort::Low, Effort::Medium, Effort::High],
        fast,
        auto: false,
        context_windows: Vec::new(),
    }
}

fn status(provider: &str, name: &str, capabilities: ProviderCapabilities) -> ProviderStatus {
    ProviderStatus {
        provider: provider.into(),
        name: name.into(),
        state: ProviderState::Ready,
        executable: Some(format!("/usr/local/bin/{provider}")),
        version: Some("1.5.19".into()),
        account: None,
        message: None,
        auth_method: None,
        install_command: None,
        sign_in_command: None,
        chat_view: Some(ChatViewStatus { capabilities, instructions: None }),
        cli: None,
    }
}

fn sample_catalogs() -> (Catalog, Catalog, Catalog) {
    let claude = Catalog {
        models: vec![
            model("claude-sonnet-4-6", "Sonnet 4.6", true),
            model("claude-opus-4-6", "Opus 4.6", false),
        ],
        commands: Vec::new(),
        default_mode: None,
        default_model: Some("claude-sonnet-4-6".into()),
    };
    let antigravity = Catalog {
        models: vec![
            model("gemini-4-neon", "Gemini 4 Neon", false),
            model("gemini-3.8-flash", "Gemini 3.8 Flash", false),
        ],
        commands: Vec::new(),
        default_mode: None,
        default_model: Some("gemini-4-neon".into()),
    };
    let gemini = Catalog {
        models: vec![model("gemini-2.5-pro", "Gemini 2.5 Pro", false)],
        commands: Vec::new(),
        default_mode: None,
        default_model: Some("gemini-2.5-pro".into()),
    };
    (claude, antigravity, gemini)
}

fn save_grouped_menu(drawn: &mut Drawn) -> Result<Vec<PathBuf>> {
    let (claude, antigravity, gemini) = sample_catalogs();
    let groups = [
        (CLAUDE, &claude),
        (ANTIGRAVITY, &antigravity),
        (GEMINI, &gemini),
    ];
    let mut active = Settings::for_provider(CLAUDE);
    active.model = Some("claude-sonnet-4-6".into());
    let (items, chosen) = grouped_rows(&groups, &active, false);
    let menu_window = drawn
        .cx
        .open_offscreen_window(size(px(320.), px(300.)), |window, cx| {
            let (rows, extent) = preview_rows(items, Some(chosen), window, cx);
            let stage = cx.new(|_| MenuStage {
                rows,
                width: extent.width,
                height: extent.height,
            });
            cx.new(|cx| Root::new(stage, window, cx))
        })
        .map_err(|error| error.to_string())?;
    let mut saved = Vec::new();
    let themes: [(&dyn Action, &str); 2] = [(&UseLightTheme, "light"), (&UseDarkTheme, "dark")];
    for (theme, shade) in themes {
        drawn.cx.update(|cx| cx.dispatch_action(theme));
        drawn.cx.run_until_parked();
        saved.push(drawn.save_window(menu_window.into(), &format!("model-menu-{shade}.png"))?);
    }
    Ok(saved)
}

pub(super) fn draw() -> Result<Vec<String>> {
    #[cfg(debug_assertions)]
    crate::sight::count_unseen(true);
    let mut drawn = Drawn::open_on_checkout(OUT, &[])?;
    let shell = drawn.shell.clone();
    let acp_caps = ProviderCapabilities {
        steer: true,
        resume: true,
        images: true,
        compact: false,
        plan: false,
        rewind: false,
        restore_files: false,
        subagents: false,
        fork: false,
        multimodal: false,
    };
    drawn.cx.update(|cx| {
        settings::update(cx, |s| s.gemini_enabled = true);
        let chats = shell.read(cx).shared.read(cx).chats().clone();
        let providers = chats.read(cx).providers().clone();
        providers.update(cx, |list, cx| {
            *list = vec![
                status(CLAUDE, "Claude Code", ProviderCapabilities::all()),
                status(ANTIGRAVITY, "Google Antigravity", acp_caps),
                status(GEMINI, "Gemini CLI", acp_caps),
            ];
            cx.notify();
        });
        shell.update(cx, |shell, cx| {
            let by = shell.win;
            shell.shared.update(cx, |shared, cx| {
                for provider in [CLAUDE, GEMINI, ANTIGRAVITY] {
                    (shared.workspace).push_tab(by, Tab::Single(Pane::new_chat(provider)));
                }
                cx.notify();
            });
        });
    });
    let mut saved = Vec::new();
    let themes: [(&dyn Action, &str); 2] = [(&UseLightTheme, "light"), (&UseDarkTheme, "dark")];
    for (theme, shade) in themes {
        drawn.cx.update(|cx| cx.dispatch_action(theme));
        saved.push(drawn.save(&format!("tabs-{shade}.png"))?);
    }
    drawn.cx.update(|cx| {
        cx.dispatch_action(&UseLightTheme);
        shell.update(cx, |shell, cx| {
            shell.shared.update(cx, |shared, cx| {
                shared.open_settings_page(shell.win, Some(SettingsPage::Accounts), cx);
            });
        });
    });
    saved.push(drawn.save("settings-accounts.png")?);
    saved.extend(save_grouped_menu(&mut drawn)?);
    Ok(saved
        .iter()
        .map(|path| format!("saved {}", path.display()))
        .collect())
}
