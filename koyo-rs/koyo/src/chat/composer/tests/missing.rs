//! What a chat says when its active provider is missing or signed out.

use gpui_kit::TestAppContext;
use koyo_agent::protocol::methods::{ProviderCapabilities, ProviderState};
use koyo_daemon::harnesses::Harness;
use koyo_daemon::harnesses::record::{self, Bringing, Had};
use koyo_gateway_control::{DeviceId, Key, kinds};

use super::{chat, provider_status, providers_are};
use crate::hosts;
use crate::place::HostId;
use crate::pool_records::{Heard, Said};
use crate::remote_access::remote_access;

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

/// A chat on a host whose copy of its harness Koyo couldn't put there says why, as the host's
/// record of bringing it there says, and follows that record as it changes.
#[gpui_kit::test]
fn a_chat_on_a_host_says_why_koyo_couldnt_put_its_harness_there(cx: &mut TestAppContext) {
    let chat = chat("chat-provider-missing-on-host", cx);
    let chats = chat
        .composer
        .read_with(cx, |composer, _| composer.chats.clone());
    let device = DeviceId::from_bytes([0xbb; 32]);
    cx.update(|cx| hosts::set_members(cx, vec![hosts::Member::unreachable(device, "buildbox")]));
    chats.update(cx, |chats, _| chats.on = HostId::Member(device));
    let mut missing = provider_status("claude", ProviderState::Missing, ProviderCapabilities::all());
    missing.name = "Claude Code".into();
    providers_are(&chats, vec![missing], cx);
    let record = |bringing: Bringing, cx: &mut TestAppContext| {
        let had = Had {
            installed: None,
            bringing: Some(bringing),
        };
        let said = Said {
            key: Key {
                kind: kinds::HARNESS,
                name: record::name(&device, Harness::Claude).parse().unwrap(),
            },
            bytes: Some(had.value()),
        };
        let access = cx.read(remote_access);
        access.update(cx, |access, cx| access.heard_harnesses(Heard::Taken(vec![said]), cx));
        cx.run_until_parked();
    };
    let detail = |cx: &TestAppContext| {
        chat.composer.read_with(cx, |composer, _| {
            let note = composer.setup_note.as_ref()?;
            Some(note.words())
        })
    };

    record(
        Bringing::Needs {
            to: "2.1.3".to_owned(),
            program: "tar".to_owned(),
        },
        cx,
    );
    assert_eq!(
        detail(cx),
        Some(vec![
            "Claude Code isn't installed".to_owned(),
            "Its installer needs tar, which buildbox doesn't have.".to_owned(),
        ])
    );
    record(
        Bringing::Failed {
            to: "2.1.3".to_owned(),
            error: "it ended with exit status: 1".to_owned(),
        },
        cx,
    );
    assert_eq!(
        detail(cx),
        Some(vec![
            "Claude Code isn't installed".to_owned(),
            "Claude Code 2.1.3 didn't install on buildbox: it ended with exit status: 1. Koyo \
             tries again."
                .to_owned(),
        ])
    );
}
