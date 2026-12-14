//! A worktree's chats on the move (`docs/hosts.md` 4.3, steps 1, 2, 8 and 9; 5.1), each host's
//! agent host the compiled one on its fake provider: a chat goes with its worktree, keeps its id
//! and its rows, and leaves the host it left; a move waits for a chat at work, which stays
//! usable, and goes once it's done; **Cancel** while it waits keeps everything where it was; a
//! move holds its chats until it ends, its service stopped meanwhile or not; and a move cut
//! while its chats are handed over is undone, the chats on the host it left alone.

use std::path::Path;

use koyo_agent::client::ClientError;
use koyo_agent::protocol::ids::ThreadId;
use koyo_agent::protocol::methods::ThreadSnapshot;
use koyo_agent::protocol::moves::Chat;
use koyo_agent::protocol::model::{ItemBody, Status, ThreadSummary};
use koyo_agent::protocol::wire::ErrorCode;
use koyo_workspace_control::{Asked, MoveState};

use crate::agents::{Between, Chats};
use crate::fix::Fix;
use crate::{
    Host, WAIT, go, held_filter, joined, moved, origin, pair, settled, until, until_kept,
    when_read, worktree_in,
};

/// The system the test's hosts run on, as a moved chat's agent is told it.
const SYSTEM: &str = if cfg!(target_os = "macos") {
    "macOS"
} else {
    "Linux"
};

/// Whether the chat's turn is done, and it said back `text`, as the fake provider does.
fn answered(text: &str) -> impl Fn(&ThreadSummary) -> bool {
    let said = format!("You said: {text}");
    move |thread| {
        thread.status == Status::Idle
            && thread.said.as_deref().is_some_and(|it| it.ends_with(&said))
    }
}

/// What the agent said last in `chat`, if it said anything.
fn said_last(chat: &ThreadSnapshot) -> Option<&str> {
    chat.items.iter().rev().find_map(|item| match &item.body {
        ItemBody::AssistantText(said) => Some(said.text.as_str()),
        _ => None,
    })
}

/// Says `text` in the chat `id`, the first turn since it moved from `from` on the host `left`
/// to `to` on `came`, and checks the agent was told so ahead of the words: the fake provider
/// says back all it's given.
fn say_after_move(
    chats: &Chats,
    id: &ThreadId,
    text: &str,
    (left, from): (&str, &Path),
    (came, to): (&str, &Path),
) {
    chats.say(id, text).unwrap();
    chats.until(id, |thread| {
        thread.status == Status::Idle
            && thread.said.as_deref() == Some("You said: <worktree-moved>")
    });
    let open = chats.open(id);
    let said = said_last(&open).unwrap();
    let was = format!("It was {} on {left} ({SYSTEM}).", from.display());
    let now = format!("It is now {} on {came} ({SYSTEM}),", to.display());
    assert!(said.contains(&was) && said.contains(&now), "{said}");
    assert!(
        said.ends_with(&format!("</worktree-moved>\n\n{text}")),
        "{said}"
    );
}

#[test]
fn a_chat_moves_with_its_worktree_keeping_its_id_and_rows_and_leaves_the_host_it_left() {
    let (a, b) = pair();
    let seed = origin(&a);
    let (app_a, app_b) = (a.clone_of(&seed), b.clone_of(&seed));
    let fix = a.worktree(&app_a, "fix");
    let (on_a, on_b) = (a.chats(), b.chats());
    let chat = on_a.create(&fix.path);
    on_a.say(&chat, "hello").unwrap();
    on_a.until(&chat, answered("hello"));
    let rows = on_a.open(&chat).items;

    let there = moved((&a, &app_a), (&b, &app_b), &fix);
    until_kept(&a, |_| settled(&a));
    let arrived = on_b.thread(&chat).expect("the chat is on b");
    assert_eq!(arrived.cwd, there.path.display().to_string());
    assert_eq!(on_b.open(&chat).items, rows);
    assert!(on_a.thread(&chat).is_none(), "and gone from a");

    say_after_move(
        &on_b,
        &chat,
        "and now on b",
        ("a", &fix.path),
        ("b", &there.path),
    );
    let rows = on_b.open(&chat).items;
    let back = moved((&b, &app_b), (&a, &app_a), &there);
    until_kept(&b, |_| settled(&b));
    let home = on_a.thread(&chat).expect("the chat is back on a");
    assert_eq!(home.cwd, back.path.display().to_string());
    assert_eq!(on_a.open(&chat).items, rows);
    assert!(on_b.thread(&chat).is_none(), "and gone from b");
    say_after_move(
        &on_a,
        &chat,
        "home again",
        ("b", &there.path),
        ("a", &back.path),
    );
}

#[test]
fn a_move_asked_while_a_chat_works_waits_with_the_chat_usable_and_goes_when_its_turn_ends() {
    let (a, b) = pair();
    let seed = origin(&a);
    let (app_a, app_b) = (a.clone_of(&seed), b.clone_of(&seed));
    let fix = a.worktree(&app_a, "fix");
    let (on_a, on_b) = (a.chats(), b.chats());
    let chat = on_a.create(&fix.path);
    on_a.say(&chat, "Stream 10 tokens a second for 5 seconds")
        .unwrap();
    on_a.until(&chat, |thread| thread.status == Status::Working);

    let asked = a.client().ask_move(&app_a, &fix.id).unwrap();
    let Asked::Movable { chats, .. } = asked else {
        panic!("it would move: {asked:?}");
    };
    let working = Chat {
        thread_id: chat.clone(),
        at_work: true,
    };
    assert_eq!(chats, vec![working]);
    let (gone, arriving) = (a.follow(&app_a), b.follow(&app_b));
    a.client()
        .start_move(&app_a, &fix.id, b.device(), Vec::new())
        .unwrap();
    until(&gone, |listed| {
        let moving = worktree_in(listed, &fix.id)?.moving?;
        (moving.state == MoveState::Waiting { chats: 1 }).then_some(())
    });
    assert_eq!(
        a.held_folders(),
        Vec::<String>::new(),
        "the chats aren't held while the move waits"
    );
    assert!(on_b.thread(&chat).is_none());

    on_a.until(&chat, |thread| thread.status == Status::Idle);
    let there = until(&arriving, |listed| worktree_in(listed, &fix.id));
    until_kept(&a, |_| settled(&a));
    let arrived = on_b
        .thread(&chat)
        .expect("the chat moved once its turn ended");
    assert_eq!(arrived.cwd, there.path.display().to_string());
    assert!(on_a.thread(&chat).is_none());
}

#[test]
fn cancelling_a_move_that_waits_for_a_chat_keeps_everything_where_it_was() {
    let (a, b) = pair();
    let seed = origin(&a);
    let (app_a, app_b) = (a.clone_of(&seed), b.clone_of(&seed));
    let fix = a.worktree(&app_a, "fix");
    let (on_a, on_b) = (a.chats(), b.chats());
    let chat = on_a.create(&fix.path);
    on_a.say(&chat, "Stream 10 tokens a second for 60 seconds")
        .unwrap();
    on_a.until(&chat, |thread| thread.status == Status::Working);
    let left = a.status(&fix.path);

    let watch = a.follow(&app_a);
    a.client()
        .start_move(&app_a, &fix.id, b.device(), Vec::new())
        .unwrap();
    until(&watch, |listed| {
        let moving = worktree_in(listed, &fix.id)?.moving?;
        (moving.state == MoveState::Waiting { chats: 1 }).then_some(())
    });
    a.client().cancel_move(&app_a, &fix.id).unwrap();
    let here = until(&watch, |listed| {
        worktree_in(listed, &fix.id).filter(|worktree| worktree.moving.is_none())
    });
    assert_eq!((&here.path, here.moves), (&fix.path, 0));
    assert_eq!(a.status(&fix.path), left);
    assert!(settled(&a) && settled(&b));
    assert_eq!(
        (a.koyo_refs(&app_a), b.koyo_refs(&app_b)),
        (String::new(), String::new())
    );
    assert!(b.listed(&app_b, &fix.id).is_none());
    assert!(on_b.thread(&chat).is_none());

    on_a.stop(&chat);
    on_a.until(&chat, |thread| thread.status == Status::Idle);
    on_a.say(&chat, "still here")
        .expect("a turn starts: nothing holds the chat");
    on_a.until(&chat, |thread| thread.status == Status::Working);
    assert_eq!(
        on_a.thread(&chat).unwrap().cwd,
        fix.path.display().to_string()
    );
}

#[test]
fn a_waiting_move_counts_the_chats_it_waits_for_as_they_finish() {
    let (a, b) = pair();
    let seed = origin(&a);
    let (app_a, app_b) = (a.clone_of(&seed), b.clone_of(&seed));
    let fix = a.worktree(&app_a, "fix");
    let on_a = a.chats();
    let chats = [on_a.create(&fix.path), on_a.create(&fix.path)];
    for chat in &chats {
        on_a.say(chat, "Stream 10 tokens a second for 60 seconds")
            .unwrap();
        on_a.until(chat, |thread| thread.status == Status::Working);
    }
    let (gone, arriving) = (a.follow(&app_a), b.follow(&app_b));
    a.client()
        .start_move(&app_a, &fix.id, b.device(), Vec::new())
        .unwrap();
    let waits = |chats| {
        until(&gone, |listed| {
            let moving = worktree_in(listed, &fix.id)?.moving?;
            (moving.state == MoveState::Waiting { chats }).then_some(())
        });
    };
    waits(2);
    on_a.stop_now(&chats[0]);
    waits(1);
    on_a.stop_now(&chats[1]);
    until(&arriving, |listed| worktree_in(listed, &fix.id));
}

/// Whether the chat `id` refuses a turn because its worktree is moving.
fn held(chats: &Chats, id: &ThreadId) -> bool {
    matches!(chats.say(id, "now"), Err(ClientError::Host(error)) if error.code == ErrorCode::Conflict)
}

#[test]
fn a_source_stopped_while_its_move_holds_the_chats_keeps_them_held_until_the_move_is_undone() {
    let (a, b) = pair();
    let fix = Fix::on(&a, &b);
    let on_a = a.chats();
    let chat = on_a.create(&fix.worktree.path);
    let fifo = held_filter(&a, &fix.app_a, ("hold", "clean"), "notes.txt");
    fix.start(&a, &b);
    let pipe = when_read(&fifo);
    assert!(held(&on_a, &chat), "the move holds the chat");

    a.stop_workspace();
    assert!(
        held(&on_a, &chat),
        "and holds it with the service that asked stopped"
    );
    go(pipe);
    a.restart_agents();
    let on_a = a.chats();
    assert!(held(&on_a, &chat), "and with its agent host started again");
    a.start_workspace();
    fix.undone(&a, &b);
    on_a.say(&chat, "here again")
        .expect("the move let go of the chat as it was undone");
    on_a.until(&chat, answered("here again"));
}

#[test]
fn a_move_cut_while_its_chats_are_handed_over_is_undone_the_chats_on_the_host_it_left_alone() {
    let (a, b) = joined(Host::start("a"), Host::with_agents_behind("b"));
    let between = Between::start(b.daemons.agent_host().dir(), &b.agents, 2);
    let fix = Fix::on(&a, &b);
    let on_a = a.chats();
    let chat = on_a.create(&fix.worktree.path);
    on_a.say(&chat, "hello").unwrap();
    on_a.until(&chat, answered("hello"));

    fix.start(&a, &b);
    between.asked.recv_timeout(WAIT).unwrap();
    let on_b = b.chats();
    assert!(
        on_b.thread(&chat).is_some(),
        "b took the chat in, and waits for its rows"
    );
    a.stop_workspace();
    between.cut();
    a.start_workspace();
    fix.undone(&a, &b);
    assert!(on_b.thread(&chat).is_none(), "b forgot what it took in");
    let here = on_a.thread(&chat).expect("the chat stays on a");
    assert_eq!(here.cwd, fix.worktree.path.display().to_string());
}
