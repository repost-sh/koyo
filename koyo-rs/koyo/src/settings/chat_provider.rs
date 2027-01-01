//! The default chat provider, where each provider's program is, and the Antigravity sign-in
//! method's settings and menu.

use gpui_kit::component::native_menu::NativeMenu;
use gpui_kit::{Action, App};
use koyo_agent::harness::Harness;
use koyo_agent::methods::AntigravityAuthMethod;

use super::{Settings, checked_menu, update};

/// Sets which provider new chats start on, from Settings → Chat.
#[derive(Clone, Debug, PartialEq, Action)]
#[action(namespace = settings, no_json)]
pub struct SetDefaultChatProvider(pub String);

/// Sets the default Antigravity sign-in method, from Settings → Chat.
#[derive(Clone, Debug, PartialEq, Action)]
#[action(namespace = settings, no_json)]
pub struct SetAntigravityAuthMethod(pub Option<AntigravityAuthMethod>);

const AUTH_CHOICES: [Option<AntigravityAuthMethod>; 5] = [
    None,
    Some(AntigravityAuthMethod::OauthPersonal),
    Some(AntigravityAuthMethod::OauthBusiness),
    Some(AntigravityAuthMethod::GeminiApiKey),
    Some(AntigravityAuthMethod::AgentPlatform),
];

pub(super) fn init(cx: &mut App) {
    cx.on_action(|SetDefaultChatProvider(provider): &SetDefaultChatProvider, cx| {
        update(cx, |settings| {
            settings.default_chat_provider.clone_from(provider);
        });
    });
    cx.on_action(
        |SetAntigravityAuthMethod(method): &SetAntigravityAuthMethod, cx| {
            update(cx, |settings| settings.antigravity_auth_method = *method);
        },
    );
}

/// Custom CLI path configured for `provider`, if any.
pub fn provider_path(settings: &Settings, provider: Harness) -> Option<&str> {
    match provider {
        Harness::Claude => settings.claude_path.as_deref(),
        Harness::Antigravity => settings.antigravity_path.as_deref(),
        Harness::Gemini => settings.gemini_path.as_deref(),
        Harness::Grok => settings.grok_path.as_deref(),
        Harness::Opencode => settings.opencode_path.as_deref(),
    }
}

/// Mutable custom CLI path slot for `provider`.
pub fn provider_path_mut(settings: &mut Settings, provider: Harness) -> &mut Option<String> {
    match provider {
        Harness::Claude => &mut settings.claude_path,
        Harness::Antigravity => &mut settings.antigravity_path,
        Harness::Gemini => &mut settings.gemini_path,
        Harness::Grok => &mut settings.grok_path,
        Harness::Opencode => &mut settings.opencode_path,
    }
}

pub fn antigravity_auth_label(method: Option<AntigravityAuthMethod>) -> &'static str {
    match method {
        None => "Automatic (Google account)",
        Some(AntigravityAuthMethod::OauthPersonal) => "Google AI (Free / Plus / Pro / Ultra)",
        Some(AntigravityAuthMethod::OauthBusiness) => "Gemini Enterprise",
        Some(AntigravityAuthMethod::GeminiApiKey) => "Gemini API key",
        Some(AntigravityAuthMethod::AgentPlatform) => "Agent Platform",
    }
}

pub fn antigravity_auth_menu(current: Option<AntigravityAuthMethod>) -> NativeMenu {
    checked_menu(
        AUTH_CHOICES,
        current,
        antigravity_auth_label,
        |method| Box::new(SetAntigravityAuthMethod(method)),
    )
}
