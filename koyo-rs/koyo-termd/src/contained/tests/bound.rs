//! A held worktree's one bound, `HELD_TERMINALS`, on the terminals opened by and for its held
//! clients, each counted until it's closed.

use super::moved::wait_for;
use super::*;

/// A held worktree keeps at most `HELD_TERMINALS` terminals its held clients opened: past them
/// an open is refused until one is closed; the person's own aren't counted.
#[test]
fn past_held_terminals_a_held_client_opens_none_until_one_closes() {
    let server = server("termd-held-bound");
    let held = held(&server, ClientKind::Relay);
    let person = person(&server);
    let opened: Vec<TerminalRecord> = (0..HELD_TERMINALS)
        .map(|n| held.open(waiting(&format!("t{n}"), of(Selector::Current))).unwrap())
        .collect();
    assert_eq!(held.open(waiting("one-more", of(Selector::Current))).map(|_| ()), Err(ErrorCode::ScopeDenied));
    assert!(person.open(waiting("persons", of(Selector::Path(server.web.clone())))).is_ok());
    let first = &opened[0].handle;
    held.ask(RequestBody::Claim { handle: first.clone(), takeover: false, reason: None }).unwrap();
    held.ask(RequestBody::Close { handle: first.clone(), force: true }).unwrap();
    held.heard_until(first, |kind| matches!(kind, EventKind::Closed));
    assert!(held.open(waiting("one-more", of(Selector::Current))).is_ok());
}

/// One bound for a held worktree, whichever way its terminals open: what the app opens for a
/// held seat of it, asked as held on the daemon's own socket, counts with what its held clients
/// open, each until it's closed, its program ended or not; a terminal run again takes no more
/// room, and the person's own take none.
#[test]
fn a_held_worktrees_terminals_count_together_whichever_way_they_opened_until_each_closes() {
    let server = server("termd-held-bound-both");
    let held = held(&server, ClientKind::Relay);
    let person = person(&server);
    let for_seat = |name: &str| OpenRequest {
        held: true,
        ..waiting(name, of(Selector::Path(server.web.clone())))
    };
    let half = HELD_TERMINALS / 2;
    for n in 0..half {
        let opened = person.open(for_seat(&format!("tab{n}"))).unwrap();
        assert!(opened.held, "opened for a seat, held");
    }
    for n in half..HELD_TERMINALS - 1 {
        assert!(held.open(waiting(&format!("t{n}"), of(Selector::Current))).unwrap().held);
    }
    let ends = OpenRequest {
        held: true,
        ..OpenRequest::new(of(Selector::Path(server.web.clone())), Naming::Exactly("ends".into()), Program::argv(vec!["/bin/sh".into(), "-c".into(), "exit 0".into()]))
    };
    let ended = person.open(ends).unwrap();
    wait_for(|| server.daemon.record(&ended.handle).is_some_and(|record| record.exit.is_some()));
    let full = Err(ErrorCode::ScopeDenied);
    assert_eq!(held.open(waiting("past", of(Selector::Current))).map(|_| ()), full);
    assert_eq!(person.open(for_seat("past")).map(|_| ()), full);
    let persons = person.open(waiting("persons", of(Selector::Path(server.web.clone())))).unwrap();
    assert!(!persons.held);
    let again = OpenRequest {
        respawn: true,
        ..waiting("ends", of(Selector::Current))
    };
    assert!(held.open(again).is_ok(), "run again, it counts already");
    person.ask(RequestBody::Close { handle: ended.handle.clone(), force: true }).unwrap();
    wait_for(|| server.daemon.record(&ended.handle).is_none());
    assert!(person.open(for_seat("past")).is_ok());
}
