//! What every call goes through: the scopes it needs, the person's confirmation of a
//! destructive call, receipts, the activity log, and the topics followers hear of.

use gpui_kit::TestAppContext;
use koyo_app_api::ops::settings::{SettingsGet, SettingsValues};
use koyo_app_api::ops::shared::NoInput;
use koyo_app_api::ops::tab::{TabList, TabListInput, TabListOutput};
use koyo_app_api::{ErrorCode, Look, Scope};
use serde_json::json;

use super::{
    CONFIRM, activity, allow, call, controlled, external, op, read_shell, send, slot, taken,
    terminal,
};
use crate::control::follows::{Asking, BATCH, Followed, Theme, Told};
use crate::control::{ActivityKind, Caller, Decision, Request, handle};
use crate::model::PaneKind;
use crate::model::Win;
use crate::settings;
use crate::test_support::{repo, select};

#[gpui_kit::test]
fn a_call_needs_every_scope_it_uses(cx: &mut TestAppContext) {
    let root = repo("control-scopes", &[("README.md", "hi\n")]);
    let rig = controlled("control-scopes", &[&root], cx);
    select(&rig.shell, &root, cx);
    allow("Claude Code", &Scope::DEFAULT_GRANT, cx);
    let agent = terminal("term_1");
    let chat = call(&agent, "tab_open", json!({ "kind": "chat" }), cx).unwrap()["pane"].clone();
    let refused = call(
        &external("Claude Code"),
        "settings_set",
        json!({ "sidebarOpenOnLaunch": false }),
        cx,
    );
    let settings = koyo_app_api::Details::Scope {
        scope: Scope::Settings,
    };
    assert_eq!(refused.unwrap_err().details, Some(settings));
    let refused = call(
        &agent,
        "tab_close",
        json!({ "pane": chat, "discard": true }),
        cx,
    );
    let destructive = koyo_app_api::Details::Scope {
        scope: Scope::Destructive,
    };
    assert_eq!(refused.unwrap_err().details, Some(destructive));
    let refused = call(&agent, "worktree_delete", json!({ "worktree": "main" }), cx).unwrap_err();
    assert_eq!(refused.code, ErrorCode::ScopeDenied);
    assert!(!cx.has_pending_prompt(), "a refused call asks nobody");
    let logged: Vec<_> = (activity(cx).into_iter())
        .filter_map(|entry| match entry.kind {
            ActivityKind::Call { operation, outcome } => Some((operation, outcome.is_ok())),
            _ => None,
        })
        .collect();
    assert_eq!(
        logged,
        [
            ("worktree_delete", false),
            ("tab_close", false),
            ("settings_set", false),
            ("tab_open", true)
        ]
        .map(|(operation, done)| (operation.to_owned(), done))
    );
}

#[gpui_kit::test]
fn a_destructive_call_goes_ahead_once_the_person_confirms(cx: &mut TestAppContext) {
    let root = repo("control-confirm", &[("README.md", "hi\n")]);
    let rig = controlled("control-confirm", &[&root], cx);
    select(&rig.shell, &root, cx);
    allow("Claude Code", &Scope::ALL, cx);
    let client = external("Claude Code");
    let chat = call(&client, "tab_open", json!({ "kind": "chat" }), cx).unwrap()["pane"].clone();
    let closing = send(
        &client,
        None,
        op("tab_close", json!({ "pane": chat, "discard": true })),
        cx,
    );
    cx.run_until_parked();
    let (question, _) = cx.pending_prompt().expect("the person is asked");
    assert_eq!(
        question,
        "“Claude Code” wants to close the tab “New chat”, stopping a chat that's working"
    );
    assert!(taken(&closing).is_none());
    let second = call(
        &client,
        "tab_close",
        json!({ "pane": chat, "discard": true }),
        cx,
    )
    .unwrap_err();
    assert_eq!(
        (second.code, second.retryable),
        (ErrorCode::RequestConflict, true)
    );
    cx.simulate_prompt_answer("Close");
    cx.run_until_parked();
    let closed = taken(&closing).unwrap().unwrap();
    assert!(closed["reopen"].is_u64(), "{closed}");
    let kinds = read_shell(&rig, cx, |shell, cx| {
        let tabs = (shell.shared.read(cx).workspace)
            .branch(shell.win)
            .unwrap()
            .tabs();
        tabs.iter()
            .map(|tab| tab.first().kind())
            .collect::<Vec<_>>()
    });
    assert_eq!(kinds, [PaneKind::Launcher], "the tab closed, its launcher pane in its place");
    let confirmed = activity(cx).into_iter().any(|entry| {
        matches!(
            entry.kind,
            ActivityKind::Confirmation {
                decision: Decision::Allowed,
                ..
            }
        )
    });
    assert!(confirmed, "the decision is logged");
}

#[gpui_kit::test]
fn a_destructive_call_the_person_cancels_is_declined_and_keeps_no_receipt(cx: &mut TestAppContext) {
    let root = repo("control-decline", &[("README.md", "hi\n")]);
    let rig = controlled("control-decline", &[&root], cx);
    select(&rig.shell, &root, cx);
    allow("Claude Code", &Scope::ALL, cx);
    let client = external("Claude Code");
    let chat = call(&client, "tab_open", json!({ "kind": "chat" }), cx).unwrap()["pane"].clone();
    let close = op("tab_close", json!({ "pane": chat, "discard": true }));
    let closing = send(&client, Some("close-1"), close.clone(), cx);
    cx.run_until_parked();
    cx.simulate_prompt_answer("Cancel");
    cx.run_until_parked();
    assert_eq!(
        taken(&closing).unwrap().unwrap_err().code,
        ErrorCode::UserDeclined
    );
    assert_eq!(
        read_shell(&rig, cx, |shell, cx| (shell.shared.read(cx).workspace)
            .branch(Win::Main)
            .unwrap()
            .tabs()
            .len()),
        1
    );
    let closing = send(&client, Some("close-1"), close, cx);
    cx.run_until_parked();
    assert!(cx.has_pending_prompt(), "a declined call kept no receipt");
    cx.executor().advance_clock(CONFIRM);
    cx.run_until_parked();
    assert_eq!(
        taken(&closing).unwrap().unwrap_err().code,
        ErrorCode::UserDeclined
    );
    let decisions: Vec<_> = (activity(cx).into_iter())
        .filter_map(|entry| match entry.kind {
            ActivityKind::Confirmation { decision, .. } => Some(decision),
            _ => None,
        })
        .collect();
    assert_eq!(decisions, [Decision::TimedOut, Decision::Denied]);
}

#[gpui_kit::test]
fn a_repeat_with_the_same_request_id_answers_the_first_result(cx: &mut TestAppContext) {
    let root = repo("control-receipts", &[("README.md", "hi\n")]);
    let rig = controlled("control-receipts", &[&root], cx);
    select(&rig.shell, &root, cx);
    let agent = terminal("term_1");
    let open = op("tab_open", json!({ "kind": "chat" }));
    let first = send(&agent, Some("open-1"), open.clone(), cx);
    cx.run_until_parked();
    let first = taken(&first).unwrap().unwrap();
    let repeat = send(&agent, Some("open-1"), open, cx);
    cx.run_until_parked();
    assert_eq!(
        taken(&repeat).unwrap().unwrap(),
        first,
        "the repeat answers the first result"
    );
    assert_eq!(
        read_shell(&rig, cx, |shell, cx| (shell.shared.read(cx).workspace)
            .branch(Win::Main)
            .unwrap()
            .tabs()
            .len()),
        1
    );
    let other = send(
        &agent,
        Some("open-1"),
        op("tab_open", json!({ "kind": "editor" })),
        cx,
    );
    cx.run_until_parked();
    assert_eq!(
        taken(&other).unwrap().unwrap_err().code,
        ErrorCode::RequestConflict
    );
    let read = send(&agent, Some("open-1"), op("tab_list", json!({})), cx);
    cx.run_until_parked();
    assert!(taken(&read).unwrap().is_ok());
    let operations: Vec<_> = (activity(cx).into_iter())
        .filter_map(|entry| match entry.kind {
            ActivityKind::Call { operation, .. } => Some(operation),
            _ => None,
        })
        .collect();
    assert_eq!(
        operations,
        ["tab_open", "tab_open"],
        "the first call and the conflict"
    );
}

/// Has `caller` follow `F` as `asked` asks, its slot.
pub(super) fn follow<F: Followed>(caller: &Caller, asked: F::Asked, cx: &mut TestAppContext) -> Told<F::Message> {
    let (followed, reply) = slot();
    let asking = Asking::<F> {
        caller: caller.clone(),
        asked,
        reply,
    };
    cx.update(|cx| handle(Request::Follow(Box::new(asking)), cx));
    taken(&followed).unwrap().unwrap()
}

#[gpui_kit::test]
fn followers_are_told_a_change_once_it_settles(cx: &mut TestAppContext) {
    let root = repo("control-topics", &[("README.md", "hi\n")]);
    let rig = controlled("control-topics", &[&root], cx);
    select(&rig.shell, &root, cx);
    let agent = terminal("term_1");
    let mut tabs = follow::<TabList>(&agent, TabListInput::default(), cx);
    let mut settings = follow::<SettingsGet>(&agent, NoInput {}, cx);
    let tabs_now = |tabs: &mut Told<_>| {
        let told = tabs.borrow_and_update().clone().unwrap();
        TabListOutput::try_from(told).unwrap().worktrees[0].tabs.len()
    };
    call(&agent, "tab_open", json!({ "kind": "chat" }), cx).unwrap();
    call(&agent, "tab_open", json!({ "kind": "chat" }), cx).unwrap();
    assert!(!tabs.has_changed().unwrap(), "changes gather first");
    cx.executor().advance_clock(BATCH);
    cx.run_until_parked();
    let listed = call(&agent, "tab_list", json!({}), cx).unwrap();
    let now = listed["worktrees"][0]["tabs"].as_array().unwrap().len();
    assert_eq!(tabs_now(&mut tabs), now, "two changes, one state");
    assert!(!settings.has_changed().unwrap(), "the settings didn't change");
    call(&agent, "settings_set", json!({ "sidebarOpenOnLaunch": true }), cx).unwrap();
    cx.executor().advance_clock(BATCH);
    cx.run_until_parked();
    assert!(!settings.has_changed().unwrap(), "a state only when it differs");
    call(&agent, "settings_set", json!({ "sidebarOpenOnLaunch": false }), cx).unwrap();
    cx.executor().advance_clock(BATCH);
    cx.run_until_parked();
    let told = settings.borrow_and_update().clone().unwrap();
    assert!(!SettingsValues::try_from(told).unwrap().sidebar_open_on_launch);
    let session = agent.session;
    cx.update(|cx| handle(Request::Ended { session }, cx));
    assert!(tabs.has_changed().is_err(), "a session ended follows nothing");
    assert!(settings.has_changed().is_err(), "a session ended follows nothing");
}

/// A theme picked on the Mac is told the look's followers, a phone among them, as its colours.
#[gpui_kit::test]
fn a_theme_picked_is_told_the_looks_followers_as_its_colours(cx: &mut TestAppContext) {
    let root = repo("control-look", &[("README.md", "hi\n")]);
    let rig = controlled("control-look", &[&root], cx);
    select(&rig.shell, &root, cx);
    let agent = terminal("term_1");
    let mut look = follow::<Theme>(&agent, (), cx);
    let told = |look: &mut Told<_>| Look::try_from(look.borrow_and_update().clone().unwrap()).unwrap();
    let own = told(&mut look);
    assert_eq!(own.dark, koyo_themes::Theme::default_for(true).colors);
    assert_eq!(own.light, koyo_themes::Theme::default_for(false).colors);
    let dracula = koyo_themes::Theme::find("dracula-default").unwrap();
    cx.update(|cx| settings::update(cx, |settings| settings.themes.pick(dracula)));
    cx.executor().advance_clock(BATCH);
    cx.run_until_parked();
    assert!(look.has_changed().unwrap(), "the look's followers are told");
    let picked = told(&mut look);
    assert_eq!(picked.dark, dracula.colors);
    assert_eq!(picked.light, own.light);
}
