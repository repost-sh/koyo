//! The default chat provider, where each provider's program is, and the Antigravity sign-in
//! method's settings and menu.

use gpui_kit::component::native_menu::NativeMenu;
use gpui_kit::{Action, App};
use koyo_agent::protocol::methods::AntigravityAuthMethod;

use super::{Settings, checked_menu, update};
use crate::providers::KnownProvider;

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
pub fn provider_path(settings: &Settings, provider: KnownProvider) -> Option<&str> {
    match provider {
        KnownProvider::Claude => settings.claude_path.as_deref(),
        KnownProvider::Antigravity => settings.antigravity_path.as_deref(),
        KnownProvider::Gemini => settings.gemini_path.as_deref(),
        KnownProvider::Opencode => settings.opencode_path.as_deref(),
    }
}

/// Mutable custom CLI path slot for `provider`.
pub fn provider_path_mut(settings: &mut Settings, provider: KnownProvider) -> &mut Option<String> {
    match provider {
        KnownProvider::Claude => &mut settings.claude_path,
        KnownProvider::Antigravity => &mut settings.antigravity_path,
        KnownProvider::Gemini => &mut settings.gemini_path,
        KnownProvider::Opencode => &mut settings.opencode_path,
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
