//! Multi-provider model dropdown grouping, provider icons, per-chat provider locking, and
//! provider capability gating (`plan`, `compact`, `rewind`).

use gpui_kit::{AppContext as _, TestAppContext};
use koyo_agent::methods::{Catalog, ProviderCapabilities, ProviderState};
use koyo_agent::model::Effort;

use super::super::model_menu::{SetModel, grouped_rows};
use super::{catalog, chat, model, provider_status, providers_are, settings, updated};
use crate::chat::chosen::Settings;
use crate::chat::tests::drawing::{settled, shell_with_chat};
use crate::test_support::draw;

fn antigravity_capabilities() -> ProviderCapabilities {
    ProviderCapabilities {
        steer: true,
        resume: true,
        images: true,
        ..ProviderCapabilities::default()
    }
}

fn agy_catalog() -> Catalog {
    Catalog {
        models: vec![
            model("gemini-4-pro", &[Effort::Low, Effort::High], false, false),
            model("gemini-4-flash", &[], false, false),
        ],
        commands: Vec::new(),
        default_mode: None,
        default_model: Some("gemini-4-pro".into()),
    }
}

#[test]
fn grouped_model_menu_puts_provider_icons_dividers_and_trailing_check() {
    let claude = catalog();
    let agy = agy_catalog();
    let groups = [("claude", &claude), ("antigravity", &agy)];
    let current = Settings {
        provider: "antigravity".to_owned(),
        model: Some("gemini-4-pro".to_owned()),
        ..Settings::default()
    };
    let (items, active) = grouped_rows(&groups, &current, false);
    assert_eq!(items.len(), 5, "3 Claude models + 2 Antigravity models");
    assert_eq!(active, 3, "opens on gemini-4-pro");
    assert!(items.iter().all(|item| item.image.is_some()));
    assert!(!items[0].apart);
    assert!(items[3].apart, "divider between Claude and Antigravity groups");
    assert!(!items[4].apart);
    assert!(
        items
            .iter()
            .enumerate()
            .all(|(i, item)| item.checked == (i == 3))
    );
}

#[gpui_kit::test]
fn new_chat_switches_provider_while_started_chat_stays_locked(cx: &mut TestAppContext) {
    let chat = chat("chat-provider-lock", cx);
    let cwd = chat
        .composer
        .read_with(cx, |composer, _| composer.cwd.clone());
    let chats = chat
        .composer
        .read_with(cx, |composer, _| composer.chats.clone());
    providers_are(
        &chats,
        vec![
            provider_status("claude", ProviderState::Ready, ProviderCapabilities::all()),
            provider_status(
                "antigravity",
                ProviderState::Ready,
                antigravity_capabilities(),
            ),
        ],
        cx,
    );
    let _agy = chats.update(cx, |chats, cx| {
        let agy = chats.catalog("antigravity", &cwd, cx);
        agy.update(cx, |held, cx| {
            *held = agy_catalog();
            cx.notify();
        });
        agy
    });

    let locked = cx
        .update_window(chat.window, |_, window, cx| {
            chat.composer
                .update(cx, |composer, cx| composer.menu_providers(window, cx))
        })
        .unwrap();
    assert_eq!(locked, ["claude"]);

    chat.says(
        &SetModel {
            provider: "antigravity".into(),
            model: "gemini-4-pro".into(),
        },
        cx,
    );
    assert_eq!(
        settings(&chat, cx).provider,
        "claude",
        "started chat ignores cross-provider SetModel"
    );
    assert_eq!(updated(&chat, cx), []);

    chat.composer.update(cx, |composer, _| {
        composer.thread = None;
        composer.settings.plan = true;
    });
    let open = cx
        .update_window(chat.window, |_, window, cx| {
            chat.composer
                .update(cx, |composer, cx| composer.menu_providers(window, cx))
        })
        .unwrap();
    assert_eq!(open, ["claude", "antigravity"]);

    chat.says(
        &SetModel {
            provider: "antigravity".into(),
            model: "gemini-4-pro".into(),
        },
        cx,
    );
    let after = settings(&chat, cx);
    assert_eq!(after.provider, "antigravity");
    assert_eq!(after.model.as_deref(), Some("gemini-4-pro"));
    assert!(
        !after.plan,
        "switching to a provider without plan capability clears plan"
    );
    let created = after.to_create(&cwd);
    assert_eq!(created.provider.as_deref(), Some("antigravity"));
}

#[gpui_kit::test]
fn unsupported_capabilities_gate_plan_compact_and_rewind(cx: &mut TestAppContext) {
    let mut snapshot = settled("0001");
    snapshot.thread.provider = "antigravity".into();
    let (window, shell, view, _thread) = shell_with_chat("chat-cap-gating", snapshot, cx);
    let chats = shell.read_with(cx, |shell, cx| shell.shared.read(cx).chats().clone());
    providers_are(
        &chats,
        vec![provider_status(
            "antigravity",
            ProviderState::Ready,
            antigravity_capabilities(),
        )],
        cx,
    );
    draw(window, cx);

    let timeline = view.read_with(cx, |view, _| view.showing().unwrap().timeline.clone());
    let can_rewind = timeline.update(cx, |timeline, cx| timeline.drawing(cx).can_go_back);
    assert!(!can_rewind, "rewind button hidden when provider lacks rewind");

    let composer = view.read_with(cx, |view, _| view.composer.clone());
    composer.update(cx, |composer, cx| {
        composer.toggle_plan(cx);
        composer.compact(cx);
    });
    let updated_count = composer.read_with(cx, |composer, _| composer.updated.len());
    assert_eq!(updated_count, 0, "plan toggle ignored when unsupported");
    let error = composer.read_with(cx, |composer, _| composer.error.clone());
    assert!(error.is_none(), "compact ignored when unsupported");
}

#[test]
fn grouped_model_menu_shows_context_window_options_for_active_model() {
    let mut grok_model = model("grok-4.7", &[Effort::High, Effort::Xhigh], false, true);
    grok_model.context_windows = vec![256_000, 500_000];
    let grok = Catalog {
        models: vec![grok_model],
        commands: Vec::new(),
        default_mode: Some(koyo_agent::model::Mode::Auto),
        default_model: Some("grok-4.7".into()),
    };
    let groups = [("grok", &grok)];
    let mut current = Settings {
        provider: "grok".to_owned(),
        model: Some("grok-4.7".to_owned()),
        ..Settings::default()
    };
    let (items, _) = grouped_rows(&groups, &current, false);
    assert_eq!(items.len(), 3, "1 model + 2 context window options");
    assert_eq!(items[1].label.as_ref(), "256K context");
    assert!(items[1].apart);
    assert!(items[1].checked, "defaults to first context window");
    assert_eq!(items[2].label.as_ref(), "500K context");
    assert!(!items[2].checked);

    current.context_window = Some(500_000);
    let (items, _) = grouped_rows(&groups, &current, false);
    assert!(!items[1].checked);
    assert!(items[2].checked, "reflects selected 500K context window");
}
