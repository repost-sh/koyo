//! What a chat says when its active provider is missing or signed out.

use gpui_kit::TestAppContext;
use koyo_agent::protocol::methods::{ProviderCapabilities, ProviderState};

use super::{chat, provider_status, providers_are};

#[gpui_kit::test]
fn a_chat_says_so_only_while_its_provider_needs_setup(cx: &mut TestAppContext) {
    let chat = chat("chat-provider-missing", cx);
    let shown = |cx: &TestAppContext| {
        chat.composer
            .read_with(cx, |composer, _| composer.setup_note.is_some())
    };
    assert!(!shown(cx));

    let chats = chat
        .composer
        .read_with(cx, |composer, _| composer.chats.clone());
    providers_are(
        &chats,
        vec![
            provider_status("claude", ProviderState::Missing, ProviderCapabilities::all()),
            provider_status(
                "antigravity",
                ProviderState::SignedOut,
                ProviderCapabilities::all(),
            ),
        ],
        cx,
    );
    cx.run_until_parked();
    assert!(shown(cx));
}
