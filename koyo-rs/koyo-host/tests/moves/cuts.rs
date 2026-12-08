use std::fs;

use koyo_workspace_control::{Arriving, Asked, Reason};

use crate::fix::Fix;
use crate::terminals::StandIn;
use crate::{
    Host, failed, go, held_filter, joined, moved, origin, pair, settled, until_kept, when_read,
};

#[test]
fn a_source_stopped_while_it_stops_the_terminals_undoes_the_move_when_it_starts_again() {
    let (a, b) = joined(Host::with_terminals("a", false), Host::start("b"));
    let terminals = StandIn::start(&a.terminal_socket());
    let fix = Fix::on(&a, &b);
    terminals.run("server", &fix.worktree.path, &fix.app_a);
    let held = terminals.hold_closing();
    fix.start(&a, &b);
    assert_eq!(held.asked.recv().unwrap(), "server");
    a.stop_workspace();
    held.go.send(()).unwrap();
    a.start_workspace();
    fix.undone(&a, &b);
    assert_eq!(
        terminals.closed(),
        ["server"],
        "what it closed stays closed"
    );
}

#[test]
fn a_source_stopped_while_it_snapshots_undoes_the_move_when_it_starts_again() {
    let (a, b) = pair();
    let fix = Fix::on(&a, &b);
    let fifo = held_filter(&a, &fix.app_a, ("hold", "clean"), "notes.txt");
    fix.start(&a, &b);
    let pipe = when_read(&fifo);
    a.stop_workspace();
    go(pipe);
    a.start_workspace();
    fix.undone(&a, &b);
}

#[test]
fn a_source_stopped_while_the_destination_receives_has_both_undo_it_when_they_next_talk() {
    let (a, b) = pair();
    let fix = Fix::on(&a, &b);
    let fifo = held_filter(&b, &fix.app_b, ("hold", "smudge"), ".env");
    fix.start(&a, &b);
    let pipe = when_read(&fifo);
    a.stop_workspace();
    go(pipe);
    until_kept(&b, |kept| kept["arriving"][0]["step"] == "arrived");
    a.start_workspace();
    fix.undone(&a, &b);
}

#[test]
fn a_destination_stopped_while_it_receives_undoes_its_part_when_the_source_next_asks() {
    let (a, b) = pair();
    let fix = Fix::on(&a, &b);
    let fifo = held_filter(&b, &fix.app_b, ("hold", "smudge"), ".env");
    fix.start(&a, &b);
    let pipe = when_read(&fifo);
    b.stop_workspace();
    go(pipe);
    b.start_workspace();
    fix.undone(&a, &b);
}

#[test]
fn a_source_stopped_at_turn_over_settles_on_one_host_when_it_starts_again() {
    let (a, b) = pair();
    let fix = Fix::on(&a, &b);
    let fifo = held_filter(&b, &fix.app_b, ("hold", "smudge"), ".env");
    fix.start(&a, &b);
    let pipe = when_read(&fifo);
    let record = fs::File::open(fix.app_b.join(".git/worktrees/fix")).unwrap();
    record.lock().unwrap();
    go(pipe);
    until_kept(&a, |kept| kept["leaving"][0]["step"] == "turnOver");
    a.stop_workspace();
    drop(record);
    a.start_workspace();
    until_kept(&a, |_| settled(&a));
    let id = &fix.worktree.id;
    let here = a.listed(&fix.app_a, id);
    let there = b.listed(&fix.app_b, id);
    match (here, there) {
        (None, Some(_)) => fix.finished(&a, &b),
        (Some(_), None) => drop(fix.undone(&a, &b)),
        both => panic!("current on both hosts or on none: {both:?}"),
    }
}

#[test]
fn a_source_stopped_as_it_parks_its_copy_parks_it_when_it_starts_again() {
    let (a, b) = pair();
    let fix = Fix::on(&a, &b);
    let fifo = held_filter(&b, &fix.app_b, ("hold", "smudge"), ".env");
    fix.start(&a, &b);
    let pipe = when_read(&fifo);
    let turning = fs::File::open(fix.app_b.join(".git/worktrees/fix")).unwrap();
    turning.lock().unwrap();
    go(pipe);
    until_kept(&a, |kept| kept["leaving"][0]["step"] == "turnOver");
    let parking = fs::File::open(fix.app_a.join(".git/worktrees/fix")).unwrap();
    parking.lock().unwrap();
    drop(turning);
    until_kept(&a, |kept| kept["leaving"][0]["step"] == "settle");
    until_kept(&b, |_| settled(&b));
    a.stop_workspace();
    drop(parking);
    a.start_workspace();
    fix.finished(&a, &b);
}

#[test]
fn a_destination_stopped_while_it_brings_its_parked_copy_forward_puts_it_back_when_settled() {
    let (a, b) = pair();
    let seed = origin(&a);
    let (app_a, app_b) = (a.clone_of(&seed), b.clone_of(&seed));
    let fix = a.worktree(&app_a, "fix");
    fs::write(fix.path.join("README.md"), "changed\n").unwrap();
    let parked = a.status(&fix.path);
    let there = moved((&a, &app_a), (&b, &app_b), &fix);
    fs::write(there.path.join("README.md"), "changed on b\n").unwrap();
    fs::write(there.path.join("zz-held.txt"), "held\n").unwrap();
    let fifo = held_filter(&a, &app_a, ("hold", "smudge"), "zz-held.txt");
    let back = b.follow(&app_b);
    b.client
        .start_move(&app_b, &there.id, a.device(), Vec::new())
        .unwrap();
    let pipe = when_read(&fifo);
    a.stop_workspace();
    go(pipe);
    a.start_workspace();
    let unmovable = failed(&back, &there.id);
    assert!(
        matches!(unmovable.reason, Reason::Failed { .. }),
        "{unmovable:?}"
    );
    assert!(settled(&a) && settled(&b));
    assert_eq!(a.status(&fix.path), parked);
    let readme = fs::read_to_string(fix.path.join("README.md")).unwrap();
    assert_eq!(readme, "changed\n");
    assert!(!fix.path.join("zz-held.txt").exists());
    let asked = b.client.ask_move(&app_b, &there.id, a.device()).unwrap();
    let to_its_copy = Asked::Movable {
        chats: Vec::new(),
        terminals: Vec::new(),
        arrival: Arriving::Parked,
    };
    assert_eq!(asked, to_its_copy);
}
