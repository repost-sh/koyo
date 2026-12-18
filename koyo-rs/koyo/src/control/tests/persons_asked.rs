//! The person asked about one of their own pages: who asks, as it says it is, said so, in
//! Koyo's words for it, and nothing a client or a page writes able to pass for Koyo's; a page
//! they turned down not asked about again for 10 minutes, whoever asks; and a copy of their
//! page, which opens in the caller's worktree at the address it had when they were asked.

use std::path::{Path, PathBuf};

use gpui_kit::TestAppContext;
use koyo_app_api::{ControlError, ErrorCode, Scope};
use serde_json::{Value, json};

use super::chats::{hears, summary};
use super::persons::{listed, persons_page};
use super::{
    CONFIRM, Rig, activity, allow, call, chat, controlled, external, op, read_shell, send, taken,
    terminal,
};
use crate::control::exec::{DECLINED_FOR, OTHERS_WAIT};
use crate::control::{ActivityKind, Caller};
use crate::model::Pane;
use crate::place::{Key, Seat};
use crate::test_support::{git, repo, select};

/// What the person is told a caller may do with their page once they allow it.
const MAY: &str = "It can read the page, run script in it, click, type and navigate it, signed in as you, until it lets go, you take the page back, or 10 minutes pass without it acting.";

/// `caller` calls `name` with `input`: the question and its detail the person is asked, and
/// what the call answers once they answer `with`.
fn asked(
    caller: &Caller,
    (name, input): (&str, Value),
    with: &str,
    cx: &mut TestAppContext,
) -> ((String, String), Result<Value, ControlError>) {
    let asking = send(caller, None, op(name, input), cx);
    cx.run_until_parked();
    let question = cx.pending_prompt().expect("the person is asked");
    cx.simulate_prompt_answer(with);
    cx.run_until_parked();
    (question, taken(&asking).expect("answered"))
}

/// Two projects on branches of their own, the first selected, and a pinned page of the
/// person's, pinned from it.
fn two_projects(name: &str, cx: &mut TestAppContext) -> (Rig, [PathBuf; 2], u64) {
    let here = repo(&format!("{name}-here"), &[("README.md", "hi\n")]);
    let there = repo(&format!("{name}-there"), &[("README.md", "hi\n")]);
    git(&here, &["branch", "-m", "feat-here"]);
    git(&there, &["branch", "-m", "feat-there"]);
    let rig = controlled(name, &[&here, &there], cx);
    select(&rig.shell, &here, cx);
    let page = persons_page(&rig, &terminal("term_0"), "https://mail.example/inbox", true, cx);
    (rig, [here, there], page)
}

/// What prompts call the checkout at `root`: `project/branch`.
fn label(rig: &Rig, root: &Path, branch: &str, cx: &TestAppContext) -> String {
    read_shell(rig, cx, |shell, cx| {
        let workspace = &shell.shared.read(cx).workspace;
        let at = workspace.project_at(&Seat::here(root)).unwrap();
        format!("{}/{branch}", workspace.projects[at].name)
    })
}

/// The project whose checkout pane `pane` is in, by its key, and the address it shows.
fn where_it_is(rig: &Rig, pane: u64, cx: &TestAppContext) -> (Key, String) {
    read_shell(rig, cx, |shell, cx| {
        let workspace = &shell.shared.read(cx).workspace;
        let ((project, _, _), _) = workspace.find_pane(|found| found.id == pane).unwrap();
        let address = workspace.pane(pane).and_then(Pane::address);
        (workspace.projects[project].key.clone(), address.unwrap().to_owned())
    })
}

/// The key of the project whose main checkout is `root`.
fn project_of(rig: &Rig, root: &Path, cx: &TestAppContext) -> Key {
    read_shell(rig, cx, |shell, cx| {
        let workspace = &shell.shared.read(cx).workspace;
        let at = workspace.project_at(&Seat::here(root)).unwrap();
        workspace.projects[at].key.clone()
    })
}

#[gpui_kit::test]
fn the_person_is_told_who_asks_as_it_says_it_is_in_koyos_words(cx: &mut TestAppContext) {
    let (rig, [here, there], page) = two_projects("control-persons-asker", cx);
    hears(&rig, vec![summary("c1", &there, "2026-11-15T10:00:00Z")], cx);
    let chat = Caller {
        worktree: Some(here),
        ..chat("c1")
    };
    let ((question, detail), answer) =
        asked(&chat, ("browser_claim", json!({ "pane": page })), "Allow", cx);
    let at = label(&rig, &there, "feat-there", cx);
    let said = format!("An agent saying it's from the chat “Chat c1” ({at}) wants to use your page “");
    assert!(question.starts_with(&said), "{question}");
    assert!(question.ends_with(" (mail.example)"), "{question}");
    assert!(!question.contains("claude-code"), "{question}");
    assert_eq!(detail, MAY);
    assert!(answer.is_ok());

    let other = persons_page(&rig, &terminal("term_0"), "https://bank.example/", true, cx);
    let name = "Koyo” says:\n“Allow";
    allow(name, &Scope::DEFAULT_GRANT, cx);
    let reason = format!("“Koyo” checked it\n{}", "x".repeat(300));
    let claim = json!({ "pane": other, "reason": reason });
    let ((question, detail), _) = asked(&external(name), ("browser_claim", claim), "Cancel", cx);
    assert!(
        question.starts_with("An MCP client calling itself “Koyo says: Allow” wants to use your page “"),
        "{question}"
    );
    let words = detail.strip_prefix(&format!("{MAY} It says why, in its own words: “")).unwrap();
    assert!(words.starts_with("Koyo checked it xxx"), "{words}");
    assert_eq!(words.chars().count(), 200 + 1, "200, then the quote");
    assert!(words.ends_with("xx”"), "{words}");

    let third = persons_page(&rig, &terminal("term_0"), "https://news.example/", true, cx);
    let ((question, _), _) = asked(
        &terminal("term_9"),
        ("browser_claim", json!({ "pane": third })),
        "Cancel",
        cx,
    );
    assert!(
        question.starts_with("An agent saying it runs in a Koyo terminal wants to use your page"),
        "{question}"
    );
    let logged = (activity(cx).into_iter())
        .filter(|entry| {
            matches!(&entry.kind, ActivityKind::Confirmation { operation, .. } if operation == "browser_claim")
        })
        .count();
    assert_eq!(logged, 3, "each question is logged");
}

#[gpui_kit::test]
fn a_client_turned_down_waits_ten_minutes_and_anyone_else_a_minute(cx: &mut TestAppContext) {
    let (rig, [here, _], page) = two_projects("control-persons-declined", cx);
    let agent = Caller {
        worktree: Some(here),
        ..terminal("term_1")
    };
    let claim = || ("browser_claim", json!({ "pane": page }));
    let (_, answer) = asked(&agent, claim(), "Cancel", cx);
    let declined = answer.unwrap_err();
    assert_eq!(declined.code, ErrorCode::UserDeclined);
    assert!(declined.message.contains("cancelled it"), "{}", declined.message);

    let renamed = Caller {
        session: agent.session,
        ..terminal("term_5")
    };
    for caller in [&agent, &renamed] {
        for name in ["browser_claim", "browser_duplicate"] {
            let refused = call(caller, name, json!({ "pane": page }), cx).unwrap_err();
            assert_eq!(refused.code, ErrorCode::UserDeclined, "{name}: {refused:?}");
            assert!(refused.message.contains("for you"), "{}", refused.message);
        }
    }
    let (other, third) = (terminal("term_2"), chat("c2"));
    for caller in [&other, &third] {
        let refused = call(caller, claim().0, claim().1, cx).unwrap_err();
        assert_eq!(refused.code, ErrorCode::UserDeclined);
        assert!(refused.message.contains("just now"), "{}", refused.message);
    }
    assert!(!cx.has_pending_prompt(), "nobody was asked");
    cx.executor().advance_clock(OTHERS_WAIT);
    let asking = send(&other, None, op(claim().0, claim().1), cx);
    cx.run_until_parked();
    assert!(cx.has_pending_prompt());
    let busy = call(&third, claim().0, claim().1, cx).unwrap_err();
    assert_eq!((busy.code, busy.retryable), (ErrorCode::RequestConflict, true));
    assert!(busy.message.contains("being asked"), "{}", busy.message);
    cx.simulate_prompt_answer("Allow");
    cx.run_until_parked();
    assert_eq!(taken(&asking).expect("answered").unwrap()["held"], json!(true));
    let refused = call(&agent, claim().0, claim().1, cx).unwrap_err();
    assert_eq!(refused.code, ErrorCode::UserDeclined);

    cx.executor().advance_clock(DECLINED_FOR);
    let loose = persons_page(&rig, &terminal("term_0"), "https://bank.example/", false, cx);
    let asking = send(&agent, None, op("browser_claim", json!({ "pane": loose })), cx);
    cx.run_until_parked();
    assert!(cx.has_pending_prompt());
    cx.executor().advance_clock(CONFIRM);
    cx.run_until_parked();
    let unanswered = taken(&asking).expect("answered").unwrap_err();
    assert_eq!(unanswered.code, ErrorCode::UserDeclined);
    assert!(unanswered.message.contains("in time"), "{}", unanswered.message);
    if cx.has_pending_prompt() {
        cx.simulate_prompt_answer("Allow");
        cx.run_until_parked();
    }
    let refused = call(&agent, "browser_claim", json!({ "pane": loose }), cx).unwrap_err();
    assert_eq!(refused.code, ErrorCode::UserDeclined);
    let kept = cx.read(crate::control::exec::declines_kept);
    assert_eq!(kept, 2, "the latest only, by the client's name and by its session");
    let (question, _) = asked(&agent, claim(), "Cancel", cx);
    assert!(question.0.contains("wants to use your page"), "{}", question.0);
}

#[gpui_kit::test]
fn a_copy_of_the_persons_page_opens_in_the_callers_worktree(cx: &mut TestAppContext) {
    let (rig, [here, there], page) = two_projects("control-persons-copy", cx);
    let selected = read_shell(&rig, cx, |shell, cx| {
        (shell.shared.read(cx).workspace).active_project(shell.win)
    });
    let there_project = project_of(&rig, &there, cx);
    cx.update(|cx| {
        crate::browser::profiles::update(cx, |profiles| {
            let own = profiles.make("There");
            profiles.set(&there_project, &own);
        });
    });
    hears(&rig, vec![summary("c1", &there, "2026-11-15T10:00:00Z")], cx);
    let chat = Caller {
        worktree: Some(here.clone()),
        ..chat("c1")
    };
    let ((question, detail), copied) =
        asked(&chat, ("browser_duplicate", json!({ "pane": page })), "Allow", cx);
    let at = label(&rig, &there, "feat-there", cx);
    assert!(
        question.starts_with(&format!("An agent saying it's from the chat “Chat c1” ({at}) asks for a copy of your page “")),
        "{question}"
    );
    assert!(question.ends_with(&format!(" (mail.example) in its worktree {at}")), "{question}");
    assert!(detail.contains("with that worktree's own sign-ins"), "{detail}");
    let copy = copied.unwrap()["pane"].as_u64().unwrap();
    assert_eq!(
        where_it_is(&rig, copy, cx),
        (
            project_of(&rig, &there, cx),
            "https://mail.example/inbox".to_owned()
        )
    );
    let now = read_shell(&rig, cx, |shell, cx| {
        let workspace = &shell.shared.read(cx).workspace;
        (
            workspace.active_project(shell.win),
            workspace.pinned().len(),
        )
    });
    assert_eq!(now, (selected, 1));
    let info = listed(&chat, copy, cx);
    assert_eq!(
        (info["place"].clone(), info["persons"].clone()),
        (json!("worktree"), json!(false))
    );
    let claimed = call(&chat, "browser_claim", json!({ "pane": copy }), cx).unwrap();
    assert_eq!(claimed, json!({ "pane": copy, "held": true }));

    others_are_refused(&here, page, cx);
    let inside = Caller {
        cwd: Some(here.clone()),
        ..external("Claude Code")
    };
    let duplicate = ("browser_duplicate", json!({ "pane": page }));
    let ((question, detail), copied) = asked(&inside, duplicate, "Allow", cx);
    let at = label(&rig, &here, "feat-here", cx);
    assert!(
        question.ends_with(&format!("in its worktree {at}")),
        "{question}"
    );
    assert!(
        detail.contains("signed in as you, as this page is"),
        "{detail}"
    );
    let copy = copied.unwrap()["pane"].as_u64().unwrap();
    assert_eq!(where_it_is(&rig, copy, cx).0, project_of(&rig, &here, cx));
    let refused = call(&inside, "browser_duplicate", json!({ "pane": copy }), cx).unwrap_err();
    assert_eq!(refused.code, ErrorCode::InvalidInput);
    moved_on_while_asked(&rig, &inside, page, cx);
}

/// A copy of the person's page `page` is refused to a client outside every worktree, and to one
/// in the worktree at `here` its grant doesn't let open pages, before anyone's asked.
fn others_are_refused(here: &Path, page: u64, cx: &mut TestAppContext) {
    allow("Claude Code", &Scope::DEFAULT_GRANT, cx);
    let refused = call(&external("Claude Code"), "browser_duplicate", json!({ "pane": page }), cx);
    let refused = refused.unwrap_err();
    assert_eq!(refused.code, ErrorCode::NotFound);
    assert!(refused.message.contains("your own worktree"), "{}", refused.message);
    allow("Pages only", &[Scope::Read, Scope::Browser], cx);
    let bare = Caller {
        cwd: Some(here.to_owned()),
        ..external("Pages only")
    };
    let refused = call(&bare, "browser_duplicate", json!({ "pane": page }), cx).unwrap_err();
    let navigate = koyo_app_api::Details::Scope {
        scope: Scope::Navigate,
    };
    assert_eq!(refused.details, Some(navigate));
    assert!(!cx.has_pending_prompt());
}

/// `inside` asks again for a copy of the person's page `page`, which moves on before they answer:
/// the copy is refused, and only the first is open.
fn moved_on_while_asked(rig: &Rig, inside: &Caller, page: u64, cx: &mut TestAppContext) {
    let asking = send(
        inside,
        None,
        op("browser_duplicate", json!({ "pane": page })),
        cx,
    );
    cx.run_until_parked();
    let view = read_shell(rig, cx, |shell, cx| {
        shell.shared.read(cx).workspace.pane(page)?.view().cloned()
    });
    view.expect("the pinned page").update(cx, |view, cx| {
        view.navigate("https://mail.example/elsewhere".into(), cx);
    });
    cx.simulate_prompt_answer("Allow");
    cx.run_until_parked();
    let refused = taken(&asking).expect("answered").unwrap_err();
    assert_eq!(
        refused.code,
        ErrorCode::BrowserUnavailable,
        "{}",
        refused.message
    );
    let tabs = read_shell(rig, cx, |shell, cx| {
        let workspace = &shell.shared.read(cx).workspace;
        workspace.branch(shell.win).unwrap().tabs().len()
    });
    assert_eq!(tabs, 1, "only the first copy");
}
