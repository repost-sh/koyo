use std::fs;
use std::time::Duration;

use koyo_workspace_control::client::REQUEST_TIMEOUT;
use koyo_workspace_control::{Arriving, Asked, Head, Key, OfferedFile};

use crate::fix::Fix;
use crate::{go, held_filter, moved, origin, pair, until, when_read, worktree_in};

#[test]
fn a_worktree_moves_with_its_work_and_comes_back_to_its_parked_copy() {
    let (a, b) = pair();
    let seed = origin(&a);
    let (app_a, app_b) = (a.clone_of(&seed), b.clone_of(&seed));
    let fix = a.worktree(&app_a, "fix");
    let here = fix.path.clone();
    fs::write(here.join("README.md"), "changed\n").unwrap();
    fs::write(here.join("staged.txt"), "staged\n").unwrap();
    a.git(&here, &["add", "staged.txt"]);
    fs::write(here.join("staged.txt"), "staged, then changed\n").unwrap();
    fs::write(here.join("untracked.txt"), "new\n").unwrap();
    fs::write(here.join(".env"), "SECRET=1\n").unwrap();
    fs::create_dir_all(here.join("build")).unwrap();
    fs::write(here.join("build/out.o"), "built on a\n").unwrap();
    let left = a.status(&here);

    let asked = a.client.ask_move(&app_a, &fix.id, b.device()).unwrap();
    let offered = vec![OfferedFile {
        path: ".env".into(),
        size: 9,
    }];
    let first = Arriving::First { files: offered };
    assert_eq!(
        asked,
        Asked::Movable {
            chats: Vec::new(),
            terminals: Vec::new(),
            arrival: first
        }
    );
    let (gone, arrived) = (a.follow(&app_a), b.follow(&app_b));
    a.client
        .start_move(&app_a, &fix.id, b.device(), vec![".env".into()])
        .unwrap();
    let there = until(&arrived, |listed| worktree_in(listed, &fix.id));
    until(&gone, |listed| {
        worktree_in(listed, &fix.id).is_none().then_some(())
    });
    assert_eq!((there.moves, there.moving.clone()), (1, None));
    assert_eq!(b.status(&there.path), left);
    assert_eq!(
        fs::read_to_string(there.path.join(".env")).unwrap(),
        "SECRET=1\n"
    );
    assert!(!there.path.join("build").exists());
    assert_eq!(
        a.koyo_refs(&app_a),
        format!(
            "refs/koyo/parked/{0}/staged\nrefs/koyo/parked/{0}/work\n",
            fix.id
        )
    );
    assert_eq!(b.koyo_refs(&app_b), "");
    assert!(here.exists(), "the copy stays parked");

    fs::write(there.path.join("on-b.txt"), "committed on b\n").unwrap();
    b.git(&there.path, &["add", "on-b.txt"]);
    b.git(&there.path, &["commit", "-q", "-m", "on b"]);
    fs::write(there.path.join("untracked.txt"), "changed on b\n").unwrap();
    fs::write(there.path.join(".env"), "SECRET=b\n").unwrap();
    let worked = b.status(&there.path);
    let tip = b.git(&there.path, &["rev-parse", "HEAD"]);

    let asked = b.client.ask_move(&app_b, &fix.id, a.device()).unwrap();
    let parked = Asked::Movable {
        chats: Vec::new(),
        terminals: Vec::new(),
        arrival: Arriving::Parked,
    };
    assert_eq!(asked, parked);
    b.client
        .start_move(&app_b, &fix.id, a.device(), Vec::new())
        .unwrap();
    let back = until(&gone, |listed| worktree_in(listed, &fix.id));
    until(&arrived, |listed| {
        worktree_in(listed, &fix.id).is_none().then_some(())
    });
    assert_eq!((&back.path, back.moves), (&here, 2));
    assert_eq!(a.status(&here), worked);
    assert_eq!(a.git(&here, &["rev-parse", "HEAD"]), tip);
    assert_eq!(fs::read_to_string(here.join(".env")).unwrap(), "SECRET=1\n");
    assert_eq!(
        fs::read_to_string(here.join("build/out.o")).unwrap(),
        "built on a\n"
    );
    assert_eq!(a.koyo_refs(&app_a), "");
    let nothing_staged = format!("refs/koyo/parked/{}/work\n", fix.id);
    assert_eq!(b.koyo_refs(&app_b), nothing_staged);
}

#[test]
fn a_first_arrival_on_a_host_without_the_project_makes_a_repository_for_it() {
    let (a, b) = pair();
    let app = a.clone_of(&origin(&a));
    let fix = a.worktree(&app, "fix");
    fs::write(fix.path.join("README.md"), "changed\n").unwrap();
    let left = a.status(&fix.path);
    let projects = b.client.subscribe();
    b.client.follow_projects().unwrap();
    a.client
        .start_move(&app, &fix.id, b.device(), Vec::new())
        .unwrap();
    let made = loop {
        match projects.recv_timeout(crate::WAIT).unwrap() {
            koyo_workspace_control::Notice::Projects(projects) if !projects.is_empty() => {
                break projects[0].clone();
            }
            _ => {}
        }
    };
    let key = Key::Remote {
        remote: "example.test/team/app".into(),
    };
    assert_eq!((&made.key, made.name.as_str()), (&key, "app"));
    assert_eq!(made.path, b.root.join("d/workspace/repositories/app.git"));
    assert_eq!(
        b.git(&made.path, &["remote", "get-url", "origin"]).trim(),
        crate::REMOTE
    );
    let arrived = b.follow(&made.path);
    let there = until(&arrived, |listed| worktree_in(listed, &fix.id));
    assert_eq!(there.path, b.root.join("w/app/fix"));
    assert_eq!(b.status(&there.path), left);
}

#[test]
fn an_arrival_that_takes_longer_than_a_call_may_still_makes_the_move() {
    let (a, b) = pair();
    let fix = Fix::on(&a, &b);
    let fifo = held_filter(&b, &fix.app_b, ("hold", "smudge"), ".env");
    fix.start(&a, &b);
    let pipe = when_read(&fifo);
    let past_a_call = REQUEST_TIMEOUT + Duration::from_secs(5);
    let _ = crossbeam_channel::after(past_a_call).recv();
    go(pipe);
    fix.finished(&a, &b);
}

#[test]
fn a_worktree_whose_branch_was_switched_elsewhere_comes_back_to_its_parked_copy() {
    let (a, b) = pair();
    let seed = origin(&a);
    let (app_a, app_b) = (a.clone_of(&seed), b.clone_of(&seed));
    let fix = a.worktree(&app_a, "fix");
    fs::write(fix.path.join("README.md"), "changed\n").unwrap();
    let parked_tip = a.git(&fix.path, &["rev-parse", "HEAD"]);
    let there = moved((&a, &app_a), (&b, &app_b), &fix);
    b.git(&there.path, &["switch", "-q", "-c", "other"]);
    fs::write(there.path.join("other.txt"), "on other\n").unwrap();
    b.git(&there.path, &["add", "other.txt"]);
    b.git(&there.path, &["commit", "-q", "-m", "on other"]);
    fs::write(there.path.join("notes.txt"), "untracked on b\n").unwrap();
    let worked = b.status(&there.path);
    let tip = b.git(&there.path, &["rev-parse", "HEAD"]);

    a.git(&app_a, &["branch", "other", "main"]);
    a.git(&app_a, &["commit", "-q", "--allow-empty", "-m", "on a"]);
    a.git(&app_a, &["branch", "-f", "other", "HEAD"]);
    a.git(&app_a, &["reset", "-q", "--hard", "HEAD~1"]);
    a.git(&app_a, &["switch", "-q", "other"]);
    let asked = b.client.ask_move(&app_b, &fix.id, a.device()).unwrap();
    let Asked::Unmovable(open) = asked else {
        panic!("it would move onto other, open on a: {asked:?}");
    };
    assert_eq!(open.message, "a has other open in another worktree.");
    a.git(&app_a, &["switch", "-q", "main"]);
    let asked = b.client.ask_move(&app_b, &fix.id, a.device()).unwrap();
    let Asked::Unmovable(ahead) = asked else {
        panic!("it would move onto a's other: {asked:?}");
    };
    assert_eq!(ahead.message, "a has commits on other that b doesn't.");
    a.git(&app_a, &["branch", "-q", "-D", "other"]);

    let back = moved((&b, &app_b), (&a, &app_a), &there);
    let on_other = Head::Branch("other".into());
    assert_eq!(
        (&back.path, back.moves, &back.head),
        (&fix.path, 2, &on_other)
    );
    assert_eq!(a.status(&fix.path), worked);
    assert_eq!(a.git(&fix.path, &["rev-parse", "HEAD"]), tip);
    let fix_there = a.git(&app_a, &["rev-parse", "fix"]);
    assert_eq!(fix_there, parked_tip, "the branch it was parked on stays");
}
