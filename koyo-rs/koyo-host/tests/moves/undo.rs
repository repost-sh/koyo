use std::fs;
use std::os::unix::fs::PermissionsExt as _;

use crate::fix::Fix;
use crate::terminals::StandIn;
use crate::{
    Host, failed, failing_filter, go, held_filter, joined, naming, pair, until_kept, when_read,
};

#[test]
fn a_move_whose_terminals_wont_stop_is_undone() {
    let (a, b) = joined(Host::with_terminals("a", false), Host::start("b"));
    let terminals = StandIn::start(&a.terminal_socket());
    let fix = Fix::on(&a, &b);
    terminals.run("server", &fix.worktree.path, &fix.app_a);
    terminals.refuse_closing();
    fix.start(&a, &b);
    let message = fix.undone(&a, &b).sentence(&naming("fix", &a, &b));
    assert!(message.starts_with("Couldn't move fix to b. "), "{message}");
}

#[test]
fn a_move_whose_snapshot_fails_is_undone() {
    let (a, b) = pair();
    let fix = Fix::on(&a, &b);
    failing_filter(&a, &fix.app_a, ("fail", "clean"), "notes.txt");
    fix.start(&a, &b);
    fix.undone(&a, &b);
}

#[test]
fn a_move_whose_fetch_fails_is_undone_on_both_hosts() {
    let (a, b) = pair();
    let fix = Fix::on(&a, &b);
    let objects = fix.app_b.join(".git/objects");
    let folders = [objects.join("pack"), objects];
    let mode = |mode| {
        for folder in &folders {
            fs::set_permissions(folder, fs::Permissions::from_mode(mode)).unwrap();
        }
    };
    mode(0o555);
    fix.start(&a, &b);
    failed(&a.follow(&fix.app_a), &fix.worktree.id);
    mode(0o755);
    fix.undone(&a, &b);
}

#[test]
fn a_move_whose_checkout_cant_be_made_is_undone_on_both_hosts() {
    let (a, b) = pair();
    let fix = Fix::on(&a, &b);
    let lock = fix.app_b.join(".git/refs/heads/fix.lock");
    fs::write(&lock, "").unwrap();
    fix.start(&a, &b);
    failed(&a.follow(&fix.app_a), &fix.worktree.id);
    fs::remove_file(&lock).unwrap();
    fix.undone(&a, &b);
}

#[test]
fn a_move_whose_files_cant_be_written_is_undone_on_both_hosts() {
    let (a, b) = pair();
    let fix = Fix::on(&a, &b);
    failing_filter(&b, &fix.app_b, ("fail", "smudge"), ".env");
    fix.start(&a, &b);
    fix.undone(&a, &b);
}

#[test]
fn a_move_whose_turn_over_fails_is_undone_on_both_hosts() {
    let (a, b) = pair();
    let fix = Fix::on(&a, &b);
    let fifo = held_filter(&b, &fix.app_b, ("hold", "smudge"), ".env");
    fix.start(&a, &b);
    let pipe = when_read(&fifo);
    let record = fs::File::open(fix.app_b.join(".git/worktrees/fix")).unwrap();
    record.lock().unwrap();
    go(pipe);
    until_kept(&a, |kept| kept["leaving"][0]["step"] == "turnOver");
    b.stop_workspace();
    drop(record);
    b.start_workspace();
    fix.undone(&a, &b);
}
