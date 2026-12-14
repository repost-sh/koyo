use std::fs;
use std::path::Path;

use koyo_workspace_control::{Arriving, Going, Head, MoveState, Reason, Worktree};

use crate::{Host, arrives, failed, going, moved, naming, origin, pair};

/// What `host` says of moving `worktree` of `project` to `to`, when it can't be made: why, and
/// the sentence the person reads of it.
fn refused(host: &Host, project: &Path, worktree: &Worktree, to: &Host) -> (Reason, String) {
    let Head::Branch(branch) = &worktree.head else {
        panic!("{worktree:?} is on no branch");
    };
    match going(host, project, &worktree.id, to) {
        Going::Stopped { reason } => {
            let sentence = reason.sentence(&naming(branch, host, to));
            (reason, sentence)
        }
        arrives @ Going::Arrives { .. } => panic!("it would move: {arrives:?}"),
    }
}

#[test]
fn each_thing_that_stops_a_move_says_so_in_its_words_and_changes_nothing() {
    let (a, b) = pair();
    let seed = origin(&a);
    let (app_a, app_b) = (a.clone_of(&seed), b.clone_of(&seed));
    let to_b = b.device();
    let listed = a.client().worktrees(&app_a).unwrap().worktrees;
    let main = listed.iter().find(|worktree| worktree.main).unwrap();
    let (reason, _) = refused(&a, &app_a, main, &b);
    assert_eq!(reason, Reason::MainCheckout);

    let merging = a.worktree(&app_a, "merging");
    a.git(&app_a, &["branch", "other", "main"]);
    fs::write(app_a.join("other.txt"), "other\n").unwrap();
    a.git(&app_a, &["switch", "-q", "other"]);
    a.git(&app_a, &["add", "other.txt"]);
    a.git(&app_a, &["commit", "-q", "-m", "other"]);
    a.git(&app_a, &["switch", "-q", "main"]);
    a.git(
        &merging.path,
        &["merge", "-q", "--no-ff", "--no-commit", "other"],
    );
    let sub = a.worktree(&app_a, "sub");
    a.git(&sub.path, &["init", "-q", "nested"]);
    let lfs = a.worktree(&app_a, "lfs");
    fs::write(lfs.path.join(".gitattributes"), "*.bin filter=lfs\n").unwrap();
    fs::write(lfs.path.join("model.bin"), "weights\n").unwrap();
    let statuses = |host: &Host, paths: &[&Path]| -> Vec<String> {
        paths.iter().map(|path| host.status(path)).collect()
    };
    let paths = [merging.path.as_path(), &sub.path, &lfs.path];
    let before = statuses(&a, &paths);
    let said = |worktree| refused(&a, &app_a, worktree, &b).1;
    assert_eq!(said(&merging), "Finish the merge in merging first.");
    assert_eq!(
        said(&sub),
        "Koyo can't move a worktree with submodules yet."
    );
    assert_eq!(
        said(&lfs),
        "Koyo can't move a worktree with Git LFS files yet."
    );
    assert_eq!(statuses(&a, &paths), before);

    let ahead = a.worktree(&app_a, "ahead");
    b.git(&app_b, &["branch", "ahead", "main"]);
    b.git(&app_b, &["commit", "-q", "--allow-empty", "-m", "on b"]);
    b.git(&app_b, &["branch", "-f", "ahead", "HEAD"]);
    b.git(&app_b, &["reset", "-q", "--hard", "HEAD~1"]);
    let open = a.worktree(&app_a, "open");
    b.worktree(&app_b, "open");
    assert_eq!(said(&ahead), "b has commits on ahead that a doesn't.");
    assert_eq!(said(&open), "b has open open in another worktree.");

    let notices = a.follow(&app_a);
    a.client()
        .start_move(&app_a, &open.id, to_b, Vec::new())
        .unwrap();
    assert_eq!(failed(&notices, &open.id), Reason::BranchOpen);
    b.stop_gateway();
    let (reason, message) = refused(&a, &app_a, &ahead, &b);
    assert_eq!((reason, message.as_str()), (Reason::Offline, "Offline"));

    assert_eq!(a.koyo_refs(&app_a), "");
    assert_eq!(b.koyo_refs(&app_b), "");
    let on_b = b.client().worktrees(&app_b).unwrap().worktrees;
    assert_eq!(on_b.len(), 2, "b's main checkout and its own open");
}

#[test]
fn a_parked_copy_that_changed_is_refused_until_its_changes_are_discarded() {
    let (a, b) = pair();
    let seed = origin(&a);
    let (app_a, app_b) = (a.clone_of(&seed), b.clone_of(&seed));
    let fix = a.worktree(&app_a, "fix");
    fs::write(fix.path.join("README.md"), "changed\n").unwrap();
    let left = a.status(&fix.path);
    let there = moved((&a, &app_a), (&b, &app_b), &fix);

    fs::write(fix.path.join("README.md"), "touched while parked\n").unwrap();
    fs::write(fix.path.join("stray.txt"), "stray\n").unwrap();
    let (reason, message) = refused(&b, &app_b, &there, &a);
    assert_eq!(reason, Reason::ParkedChanged);
    assert_eq!(message, "a's copy of fix changed after the work left it.");
    let notices = b.follow(&app_b);
    b.client()
        .start_move(&app_b, &there.id, a.device(), Vec::new())
        .unwrap();
    assert_eq!(failed(&notices, &there.id), Reason::ParkedChanged);
    let still = b.listed(&app_b, &there.id).unwrap();
    assert!(matches!(
        still.moving.map(|moving| moving.state),
        Some(MoveState::Failed { .. })
    ));
    assert_eq!(
        fs::read_to_string(fix.path.join("README.md")).unwrap(),
        "touched while parked\n",
        "the copy kept what changed in it"
    );

    let key = a.client().projects().unwrap()[0].key.clone();
    a.client().discard_parked_changes(&key, &fix.id).unwrap();
    assert_eq!(a.status(&fix.path), left);
    assert!(!fix.path.join("stray.txt").exists());
    let asked = b.client().ask_move(&app_b, &there.id).unwrap();
    assert_eq!(asked, arrives(&a, Arriving::Parked));
}
