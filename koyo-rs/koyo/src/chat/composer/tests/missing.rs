//! What a chat says when its active provider is missing or signed out, and how long it says it:
//! until its host has what it lacked, which the host tells of the pool's account in use, or
//! until Check again, for what the host can't tell.

use std::sync::{Arc, Mutex};

use gpui_kit::TestAppContext;
use koyo_agent::protocol::ids::ThreadId;
use koyo_agent::protocol::methods::{Account, ProviderCapabilities, ProviderState, ProviderStatus};
use koyo_daemon::harnesses::Harness;
use koyo_daemon::harnesses::record::{self, Bringing, Had};
use koyo_gateway_control::{DeviceId, Key, kinds};
use serde_json::json;

use super::{catalog, chat, provider_status, providers_are};
use crate::chat::catalog::ProvidersAsk;
use crate::chat::tests::asks::Asking;
use crate::chat::tests::drawing::settled;
use crate::chat::tests::stand_in::{Reply, StandIn, until};
use crate::hosts;
use crate::place::HostId;
use crate::pool_records::{Heard, Said};
use crate::remote_access::remote_access;
use crate::test_support::{click, drawn};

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

/// What Koyo's copy of Claude Code on a host says of signing in, which nobody does there.
const ADD_AN_ACCOUNT: &str = "Add a Claude account in Settings → Accounts.";

/// A chat's host whose Claude Code runs as the pool's account in use alone, as a server's copy
/// does: signed out while it's given none.
struct PoolHost {
    stand_in: StandIn,
    /// The account in use as the host has it now, its email.
    given: Arc<Mutex<Option<&'static str>>>,
}

impl PoolHost {
    /// The host of `chat`, which lists the chat as its tab shows it, reached and asked how its
    /// providers stand: given no account yet.
    fn of(name: &str, chat: &Asking, cx: &mut TestAppContext) -> PoolHost {
        let chats = chat.composer.read_with(cx, |composer, _| composer.chats.clone());
        let id = ThreadId("0001".into());
        let listed = chats.read_with(cx, |chats, _| chats.summary(&id).cloned().unwrap());
        let given = Arc::new(Mutex::new(None));
        let has = Arc::clone(&given);
        let stand_in = StandIn::start(name, move |request| {
            Reply::of(match request["method"].as_str().unwrap_or_default() {
                "threads.watch" => json!([listed]),
                "threads.open" => serde_json::to_value(settled("0001")).unwrap(),
                "catalog" => serde_json::to_value(catalog()).unwrap(),
                "providers.status" => json!([claude_as(*has.lock().unwrap())]),
                _ => json!({}),
            })
        });
        chats.update(cx, |chats, cx| {
            chats.use_over(stand_in.connecting(), cx);
            chats.connect(cx);
        });
        PoolHost { stand_in, given }
    }

    /// The host is given `account` from now on, and nothing says so: as what the host can't
    /// tell of, a sign-in in a terminal there.
    fn has(&self, account: Option<&'static str>) {
        *self.given.lock().unwrap() = account;
    }

    /// The pool's account in use reached the host, `account`, or none as the last is removed:
    /// its gateway gave it, and it tells its clients that how its providers stand changed.
    fn is_given(&self, account: Option<&'static str>) {
        self.has(account);
        self.stand_in.tell(&json!({ "event": "providers.changed", "params": {} }));
    }

    /// Whether each ask of how the host's providers stand had it look again, in order.
    fn asks(&self) -> Vec<bool> {
        (self.stand_in.of("providers.status").iter())
            .map(|params| params["refresh"] == true)
            .collect()
    }

    /// How many times the host was asked to look again at how its providers stand, and not to
    /// say what it knows.
    fn looked_again(&self) -> usize {
        self.asks().into_iter().filter(|again| *again).count()
    }
}

/// How the host's Claude Code stands, run as `account`: ready as it, or signed out with none.
fn claude_as(account: Option<&str>) -> ProviderStatus {
    let state = match account {
        Some(_) => ProviderState::Ready,
        None => ProviderState::SignedOut,
    };
    ProviderStatus {
        name: "Claude Code".into(),
        account: account.map(|email| Account {
            email: Some(email.into()),
            plan: None,
        }),
        message: account.is_none().then(|| ADD_AN_ACCOUNT.to_owned()),
        ..provider_status("claude", state, ProviderCapabilities::all())
    }
}

/// What the chat's sign-in notice says, a line each; none while it shows none.
fn notice(chat: &Asking, cx: &mut TestAppContext) -> Option<Vec<String>> {
    let button = drawn(chat.window, "chat-provider-check-again", cx);
    let said = chat.composer.read_with(cx, |composer, _| {
        composer.setup_note.as_ref().map(super::super::notes::SetupNote::words)
    });
    assert_eq!(said.is_some(), button.is_some(), "Check again shows with the notice alone");
    said
}

/// The chat asks to sign in, as a tab opened before any account does.
fn asks_to_sign_in(chat: &Asking, cx: &mut TestAppContext) {
    let asks = Some(vec!["Sign in to Claude Code".to_owned(), ADD_AN_ACCOUNT.to_owned()]);
    until(cx, "the chat asks to sign in", |cx| notice(chat, cx) == asks);
}

/// D-43: a chat tab opened before any account kept asking to sign in after Add Account put one
/// in use, until Check again. It follows its host: the notice goes once the host has the account
/// in use, comes back once the last is removed, and goes again as another is picked.
#[gpui_kit::test]
fn a_chat_asking_to_sign_in_stops_once_its_host_has_the_account_in_use(cx: &mut TestAppContext) {
    let chat = chat("chat-follows-accounts", cx);
    let host = PoolHost::of("chat-follows-accounts-host", &chat, cx);
    asks_to_sign_in(&chat, cx);

    host.is_given(Some("ana@example.com"));
    until(cx, "the notice goes once the host has the account in use, without Check again", |cx| {
        notice(&chat, cx).is_none()
    });
    host.is_given(None);
    asks_to_sign_in(&chat, cx);
    host.is_given(Some("bo@example.com"));
    until(cx, "the notice goes once the host has another account in use", |cx| {
        notice(&chat, cx).is_none()
    });
    assert_eq!(host.looked_again(), 0, "the host knows what it's given");
}

/// What the host can't tell of, as a sign-in in a terminal there, leaves the notice until Check
/// again is pressed, which has the host look again.
#[gpui_kit::test]
fn check_again_has_the_host_look_again_for_what_it_cant_tell_of(cx: &mut TestAppContext) {
    let chat = chat("chat-check-again", cx);
    let host = PoolHost::of("chat-check-again-host", &chat, cx);
    asks_to_sign_in(&chat, cx);

    host.has(Some("ana@example.com"));
    cx.run_until_parked();
    assert!(notice(&chat, cx).is_some(), "nothing told the chat");
    click(chat.window, "chat-provider-check-again", cx);
    until(cx, "the notice goes once Check again is pressed", |cx| notice(&chat, cx).is_none());
    assert_eq!(host.looked_again(), 1);
}

/// The host answers each ask as its answer is ready, a probe of Claude Code later than what it
/// knows already: so the chats have one ask out at a time, and what they hold is the answer to
/// the last. Asks made while one is out make one more once it's answered, which has the host
/// look again if any of them meant it to.
#[gpui_kit::test]
fn asks_made_while_one_is_out_make_one_more_once_it_is_answered(cx: &mut TestAppContext) {
    let chat = chat("chat-asks-in-turn", cx);
    let host = PoolHost::of("chat-asks-in-turn-host", &chat, cx);
    asks_to_sign_in(&chat, cx);
    let chats = chat.composer.read_with(cx, |composer, _| composer.chats.clone());
    let idle = |cx: &mut TestAppContext| {
        chats.read_with(cx, |chats, _| matches!(chats.asking_providers, ProvidersAsk::Idle))
    };
    until(cx, "every ask the reaching made is answered", idle);
    let before = host.asks().len();

    chats.update(cx, |chats, cx| {
        for refresh in [false, true, false] {
            chats.ask_for_provider(refresh, cx);
        }
    });
    until(cx, "the asks are answered", idle);
    assert_eq!(host.asks()[before..], [false, true]);
}
