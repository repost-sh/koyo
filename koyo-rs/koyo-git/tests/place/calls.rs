//! Each of git's call shapes in the container: what it prints read, a query that finds nothing,
//! a command run for its effect, an answer by its exit status, an answer that may be none, git
//! that runs no program of the person's, the checkout's git folder read, and a fetch served
//! through the exec's own streams.

use koyo_git::{Head, Ref, Repo, Snapshot};
use koyo_place::testing::ran;

use super::{git, spelled, web};

#[test]
fn each_call_shape_runs_in_the_container_as_koyo_in_the_folder_it_is_about() {
    let web = web("git-place-calls");
    let [first, tip] = &web.commits;
    let (repository, checkout) = (spelled(&web.repository), spelled(&web.checkout));

    let (repo, listed) = Repo::open_listing(&web.place, &web.checkout).unwrap();
    assert_eq!(repo.path(), web.repository);
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].path, web.checkout);
    assert_eq!(listed[0].head, Head::Branch("main".into()));
    assert_eq!(web.ran_in(0), std::slice::from_ref(&checkout));

    let at = web.execs();
    assert_eq!(repo.tip(&Ref::Local("main".into())).unwrap().as_ref(), Some(tip));
    assert_eq!(repo.tip(&Ref::Local("gone".into())).unwrap(), None);
    assert!(repo.contains(tip, first).unwrap());
    assert!(!repo.contains(first, tip).unwrap());
    git(&web.repository, &["config", "branch.main.base", "origin/main"]);
    assert_eq!(repo.recorded_base("main").as_deref(), Some("origin/main"));
    assert_eq!(repo.recorded_base("gone"), None);
    assert_eq!(web.ran_in(at), vec![repository.clone(); 6]);

    let at = web.execs();
    let kept = Snapshot {
        tip: first.clone(),
        staged: None,
        work: tip.clone(),
    };
    repo.park("copy", &kept).unwrap();
    let parked = git(&web.repository, &["rev-parse", "refs/koyo/parked/copy/work"]);
    assert_eq!(parked.trim(), tip);
    repo.unpark("copy").unwrap();
    assert_eq!(git(&web.repository, &["for-each-ref", "refs/koyo"]), "");
    assert!(web.ran_in(at).iter().all(|cwd| *cwd == repository));
    let hookless = ran(&web.standin).split_off(at);
    let setting = |key: &str| hookless.iter().any(|ran| ran.environment.contains_key(key));
    assert!(setting("GIT_CONFIG_KEY_0") && setting("GIT_CONFIG_VALUE_0"));

    let at = web.execs();
    let loss = repo.inspect_removal(&web.checkout).unwrap();
    assert_eq!((loss.head, loss.changes.len()), (Head::Branch("main".into()), 0));
    let mut expected = vec![checkout.clone(); 3];
    expected.extend([repository.clone(), repository]);
    assert_eq!(web.ran_in(at), expected);

    let git_dir = koyo_git::git_dir(&web.place, &web.checkout).unwrap();
    assert_eq!(git_dir, web.repository.join("worktrees/web"));
    let read = (web.standin.requests().into_iter())
        .find(|request| request.method == "GET" && request.path().ends_with("/files"));
    assert_eq!(read.unwrap().query("path"), Some(format!("{checkout}/.git")));

    for ran in ran(&web.standin) {
        assert_eq!(ran.program[0], "git");
        assert_eq!(ran.environment.get("LC_ALL").map(String::as_str), Some("C"));
        assert_eq!(ran.environment.get("USER").map(String::as_str), Some("koyo"));
    }
    let settings = ["core.hooksPath", "/dev/null", "core.fsmonitor", "GIT_"];
    web.standin.assert_nothing_on_a_command_line(&settings);
}

#[test]
fn a_fetch_is_served_from_the_containers_repository_through_the_execs_streams() {
    let web = web("git-place-serve");
    let repo = Repo::open(&web.place, &web.checkout).unwrap();
    let at = web.execs();

    let asked = b"0014command=ls-refs\n00010000";
    let mut answered = Vec::new();
    (repo.serve_fetch(Some("version=2"), &asked[..], &mut answered)).unwrap();

    let answered = String::from_utf8_lossy(&answered);
    assert!(answered.starts_with("000eversion 2\n"), "{answered}");
    let main = format!("{} refs/heads/main", web.commits[1]);
    assert!(answered.contains(&main), "{answered}");
    let repository = spelled(&web.repository);
    assert_eq!(web.ran_in(at), [repository.clone(), repository.clone()]);
    let served = ran(&web.standin).pop().unwrap();
    assert_eq!(served.program, ["git", "upload-pack", &repository]);
    let protocol = served.environment.get("GIT_PROTOCOL");
    assert_eq!(protocol.map(String::as_str), Some("version=2"));
    web.standin.assert_nothing_on_a_command_line(&["version=2", "/dev/null"]);
}
