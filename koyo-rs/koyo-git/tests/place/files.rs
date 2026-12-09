//! The container's files as koyo-git reads and writes them there: the ignored files a first
//! arrival offers, looked at with one `stat`; a snapshot's own index, copied, staged into and
//! removed through Incus; and a new worktree's folder, made with `mkdir -p`, its name chosen
//! among those one `stat` finds taken.

use koyo_git::{Head, NewWorktree, OfferedFile, Ref, Repo, Start};
use koyo_place::testing::ran;

use super::{git, spelled, web};

#[test]
fn the_containers_files_are_looked_at_copied_made_and_removed_there() {
    let web = web("git-place-files");
    std::fs::write(web.checkout.join(".env"), "TOKEN=1\n").unwrap();
    std::fs::write(web.checkout.join("new.txt"), "new\n").unwrap();
    let checkout = spelled(&web.checkout);

    let offered = koyo_git::offered_files(&web.place, &web.checkout).unwrap();
    let env = OfferedFile {
        path: ".env".into(),
        size: 8,
    };
    assert_eq!(offered, [env]);
    let looked = ran(&web.standin).pop().unwrap();
    assert_eq!(looked.program[..2], ["stat", "--printf"]);
    let at = (looked.program.last().unwrap(), &looked.exec.cwd);
    assert_eq!(at, (&".env".to_owned(), &checkout));

    let repo = Repo::open(&web.place, &web.checkout).unwrap();
    assert_eq!(repo.refusal(&web.checkout).unwrap(), None);
    let snapshot = repo.snapshot(&web.checkout, "m1", &[".env".to_owned()]).unwrap();
    assert_eq!(snapshot.tip, web.commits[1]);
    let work = git(&web.repository, &["ls-tree", "--name-only", &snapshot.work]);
    assert_eq!(work, ".gitignore\napp.txt\nnew.txt\n");
    let carried = git(&web.repository, &["ls-tree", "--name-only", "refs/koyo/moves/m1/files"]);
    assert_eq!(carried, ".env\n");
    let git_dir = web.repository.join("worktrees/web");
    let left: Vec<_> = (std::fs::read_dir(&git_dir).unwrap())
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .filter(|name| name.starts_with("koyo-"))
        .collect();
    assert_eq!(left, Vec::<String>::new());
    let given: Vec<String> = ran(&web.standin).into_iter().filter_map(|ran| ran.given).collect();
    let files: Vec<(String, String)> = (web.standin.requests().into_iter())
        .filter(|request| request.path().ends_with("/files"))
        .filter(|request| request.header("X-Incus-type") != Some("directory"))
        .map(|request| (request.method.clone(), request.query("path").unwrap()))
        .filter(|(_, path)| !given.contains(path))
        .collect();
    let index = spelled(&git_dir.join("index"));
    assert_eq!(files[0], ("GET".to_owned(), index));
    let own = &files[1].1;
    assert_eq!(files[1..3], [("POST".into(), own.clone()), ("DELETE".into(), own.clone())]);
    assert_eq!(files[3].0, "DELETE");
    let committed = (ran(&web.standin).into_iter())
        .find(|ran| ran.program[1] == "commit-tree")
        .unwrap();
    let identity = committed.environment.get("GIT_AUTHOR_EMAIL");
    assert_eq!(identity.map(String::as_str), Some("moves@koyo.codes"));

    std::fs::create_dir_all(web.checkout.join("trees/fix")).unwrap();
    let at = web.execs();
    let new = NewWorktree {
        name: "Fix".into(),
        start: Start::NewBranch {
            base: Ref::Local("main".into()),
            prefix: None,
        },
        parent: web.checkout.join("trees"),
    };
    let made = repo.create_worktree(&new).unwrap();
    assert_eq!(made.path, web.checkout.join("trees/fix-2"));
    assert_eq!(made.head, Head::Branch("fix-2".into()));
    let execs = ran(&web.standin).split_off(at);
    let parent = spelled(&web.checkout.join("trees"));
    assert_eq!(execs[0].program, ["mkdir", "-p", "--", &parent]);
    assert_eq!(execs[0].exec.cwd, "/");
    assert_eq!(execs[1].program[..3], ["stat", "-L", "--printf"]);
    assert_eq!(execs[1].exec.cwd, parent);
    assert_eq!(execs.last().unwrap().program[0], "realpath");

    web.ran_in(0);
    web.standin.assert_nothing_on_a_command_line(&["moves@koyo.codes", ".index", "core.hooksPath"]);
}
