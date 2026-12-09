//! A new worktree in Cloud (`docs/cloud.md` 3.5): the bases with an environment, the ignored files
//! of the main checkout taken along into a repository of the making's own, the server's taking
//! the base alone, and the checkout made in a container's repository at its own folder. A move
//! into Cloud (3.6): its ignored files in a repository of the move's own, the rest of it in the
//! server's and the container's, and its environment made from its work, which then leaves none
//! of the work in it.

use koyo_git::{CarriedFile, Kept, NewWorktree, Ref, Start, environment_in, write_files};

use super::*;

/// mini's `main` with a `.koyo/` environment on the branch `env`.
fn with_environment(hosts: &Hosts) -> String {
    let app = hosts.mini.path();
    git(app, &["checkout", "--quiet", "-b", "env"]);
    write(app, ".koyo/koyo.yml", "install: make\n");
    write(app, ".koyo/flake.nix", "{ }\n");
    git(app, &["add", ".koyo"]);
    git(app, &["commit", "--quiet", "-m", "environment"]);
    git(app, &["checkout", "--quiet", "main"]);
    commit(app, "env")
}

#[test]
fn the_bases_with_an_environment_are_told_apart_and_read() {
    let hosts = Hosts::new();
    let tip = with_environment(&hosts);
    let main = Ref::Local("main".into());
    let env = Ref::Local("env".into());
    let mut branches = hosts.mini.branches().unwrap();
    branches.sort_by_key(Ref::full);
    assert_eq!(hosts.mini.with_environment(&branches).unwrap(), [env]);
    assert_eq!(hosts.mini.with_environment(&[]).unwrap(), Vec::<Ref>::new());
    let found = hosts.mini.environment_at(&tip).unwrap().unwrap();
    let tree = git(hosts.mini.path(), &["rev-parse", &format!("{tip}:.koyo")]);
    assert_eq!(found.tree, tree.trim());
    assert_eq!(found.yml, b"install: make\n");
    let main_tip = commit(hosts.mini.path(), &main.full());
    assert_eq!(hosts.mini.environment_at(&main_tip).unwrap(), None);
}

#[test]
fn a_new_worktree_s_files_reach_the_making_s_own_repository_and_never_the_server_s() {
    let hosts = Hosts::new();
    let app = hosts.mini.path().to_owned();
    write(&app, ".env", "SECRET=mini\n");
    write(&app, "web/.env", "WEB=mini\n");
    let ticked = [".env", "web/.env"].map(str::to_owned);
    hosts.mini.carry_sent(&app, "f1", &ticked).unwrap();
    let server = hosts.buildbox();
    let own = server.init_beside(&hosts.root.0.join("buildbox/makings/w1.git")).unwrap();

    let main = Ref::Local("main".into());
    hosts.serve(&hosts.mini, "f1", |pipe, args| {
        own.fetch_base_through(&main, "f1", (pipe, args), true).unwrap();
    });
    let tip = server.take_base(own.path(), "f1").unwrap();

    assert_eq!(tip, commit(&app, "main"));
    let carried = own.sent_files("f1").unwrap();
    let file = |path: &str, text: &str| CarriedFile {
        path: path.to_owned(),
        bytes: text.as_bytes().to_vec(),
        executable: false,
    };
    assert_eq!(carried, [file(".env", "SECRET=mini\n"), file("web/.env", "WEB=mini\n")]);
    assert_eq!(server.sent_files("f1").unwrap(), Vec::<CarriedFile>::new());
    let objects = git(server.path(), &["cat-file", "--batch-all-objects", "--batch-check"]);
    let secret = git(&app, &["hash-object", ".env"]);
    assert!(!objects.contains(secret.trim()), "the server's repository has the file");
    let alternates = std::fs::read_to_string(own.path().join("objects/info/alternates"));
    assert_eq!(alternates.unwrap().trim(), server.path().join("objects").to_str().unwrap());

    let checkout = hosts.root.0.join("buildbox/checkout");
    write(&checkout, "web/.env", "already here\n");
    let written = write_files(&Place::Here, &checkout, &carried).unwrap();
    assert_eq!(written, [".env"]);
    assert_eq!(read(&checkout, ".env"), "SECRET=mini\n");
    assert_eq!(read(&checkout, "web/.env"), "already here\n");

    hosts.mini.forget_sent("f1").unwrap();
    hosts.mini.forget_sent("f1").unwrap();
    assert_eq!(git(&app, &["for-each-ref", "refs/koyo"]), "");
    server.forget_base("f1").unwrap();
    assert_eq!(git(server.path(), &["for-each-ref", "refs/koyo"]), "");
}

#[test]
fn a_container_s_checkout_is_made_at_its_own_folder_on_its_branch_or_refused() {
    let hosts = Hosts::new();
    let server = hosts.buildbox();
    let tip = commit(hosts.mini.path(), "main");
    let kept = server.keep_base(&Ref::Local("main".into()), "b1");
    assert!(kept.is_err(), "the server has no main yet");
    hosts.serve(&hosts.mini, "b1", |pipe, args| {
        let main = Ref::Local("main".into());
        server.fetch_base_through(&main, "b1", (pipe, args), false).unwrap();
    });
    let own = Repo::init_bare(&Place::Here, &hosts.root.0.join("container/repo.git"), None).unwrap();
    assert_eq!(own.take_base(server.path(), "b1").unwrap(), tip);

    let new = NewWorktree {
        name: "Fix It".into(),
        start: Start::NewBranch {
            base: Ref::Local("main".into()),
            prefix: Some("me".into()),
        },
        parent: hosts.root.0.join("container/work"),
    };
    let folder = hosts.root.0.join("container/work/app-fix-it");
    let made = own.create_worktree_in(&new, &folder, &tip).unwrap();
    assert_eq!(made.head, koyo_git::Head::Branch("me/fix-it".into()));
    assert_eq!(made.path, std::fs::canonicalize(&folder).unwrap());
    assert_eq!(git(&folder, &["config", "branch.me/fix-it.base"]).trim(), "main");
    let again = own.create_worktree_in(&new, &hosts.root.0.join("container/work/again"), &tip);
    assert!(again.unwrap_err().message.contains("already exists"));

    let tracking = NewWorktree {
        name: String::new(),
        start: Start::Existing(Ref::Remote {
            remote: "origin".into(),
            branch: "shared".into(),
        }),
        parent: hosts.root.0.join("container/work"),
    };
    let shared = hosts.root.0.join("container/work/app-shared");
    own.create_worktree_in(&tracking, &shared, &tip).unwrap();
    assert_eq!(git(&shared, &["branch", "--show-current"]).trim(), "shared");
    assert_eq!(git(&shared, &["config", "branch.shared.merge"]).trim(), "refs/heads/shared");
    own.forget_base("b1").unwrap();
    assert_eq!(git(own.path(), &["for-each-ref", "refs/koyo"]), "");
}

/// A container's own repository on `main`, and its checkout on `fix-it`: two commits of its own,
/// and `spike` from the first with one of its own; and the server's repository, which has `main`.
fn a_container(hosts: &Hosts) -> (Repo, Repo, PathBuf) {
    let server = hosts.buildbox();
    let tip = commit(hosts.mini.path(), "main");
    let own = Repo::init_bare(&Place::Here, &hosts.root.0.join("container/repo.git"), None).unwrap();
    let app = hosts.mini.path().to_str().unwrap();
    for repo in [&server, &own] {
        git(repo.path(), &["fetch", "--quiet", app, "+refs/heads/main:refs/heads/main"]);
    }
    let new = NewWorktree {
        name: "Fix It".into(),
        start: Start::NewBranch {
            base: Ref::Local("main".into()),
            prefix: None,
        },
        parent: hosts.root.0.join("container/work"),
    };
    let checkout = hosts.root.0.join("container/work/app-fix-it");
    own.create_worktree_in(&new, &checkout, &tip).unwrap();
    for name in ["c1", "c2"] {
        git(&checkout, &["commit", "--quiet", "--allow-empty", "-m", name]);
    }
    git(&checkout, &["branch", "spike", "HEAD~1"]);
    let spike = hosts.root.0.join("container/work/spike");
    git(&checkout, &["worktree", "add", "--quiet", spike.to_str().unwrap(), "spike"]);
    git(&spike, &["commit", "--quiet", "--allow-empty", "-m", "s1"]);
    (server, own, checkout)
}

/// Fetches the container's branches into `server` from its checkout `checkout`, as `koyo
/// container exec` serves it from there.
fn keep(server: &Repo, checkout: &Path, as_itself: Option<&str>, holding: bool) {
    let words = ["upload-pack".as_ref(), checkout.as_os_str()];
    server.fetch_kept((Path::new("git"), &words), "w1", as_itself, holding).unwrap();
}

fn refs(repo: &Repo) -> String {
    git(repo.path(), &["for-each-ref", "--format=%(refname)"])
}

#[test]
fn a_container_s_branches_are_kept_by_the_server_and_its_removal_counted_there() {
    let hosts = Hosts::new();
    let (server, own, checkout) = a_container(&hosts);

    keep(&server, &checkout, Some("fix-it"), false);
    let kept = "refs/heads/fix-it\nrefs/heads/main\nrefs/koyo/worktrees/w1/fix-it\n\
        refs/koyo/worktrees/w1/main\nrefs/koyo/worktrees/w1/spike\n";
    assert_eq!(refs(&server), kept);
    assert_eq!(commit(server.path(), "fix-it"), commit(&checkout, "HEAD"));

    git(own.path(), &["worktree", "remove", "--force", "../work/spike"]);
    git(&checkout, &["branch", "--quiet", "-D", "spike"]);
    keep(&server, &checkout, None, true);
    let held = "refs/heads/fix-it\nrefs/heads/main\nrefs/koyo/removing/w1\n\
        refs/koyo/worktrees/w1/fix-it\nrefs/koyo/worktrees/w1/main\n";
    assert_eq!(refs(&server), held);

    let loss = own.inspect_kept_removal(&checkout, &server, "w1", true).unwrap();
    assert_eq!(loss.head, koyo_git::Head::Branch("fix-it".into()));
    assert_eq!((loss.unmerged, loss.made_here), (2, true));
    git(server.path(), &["update-ref", "refs/koyo/worktrees/w2/x", "fix-it~1"]);
    let loss = own.inspect_kept_removal(&checkout, &server, "w1", true).unwrap();
    assert_eq!(loss.unmerged, 1, "another container's branch holds c1");

    let tip = commit(&checkout, "HEAD");
    git(&checkout, &["commit", "--quiet", "--allow-empty", "-m", "c3"]);
    let moved = own.inspect_kept_removal(&checkout, &server, "w1", true).unwrap();
    assert!(moved.exceeds(&loss));
    keep(&server, &checkout, Some("fix-it"), false);
    let refused = server.delete_kept("w1", "fix-it", true, &tip).unwrap_err();
    assert_eq!(refused.message, "fix-it has new commits, so it was kept.");
    let now = commit(&checkout, "HEAD");
    assert_eq!(server.kept_tip("w1", "fix-it").unwrap(), Some(now.clone()));
    server.delete_kept("w1", "fix-it", true, &now).unwrap();
    assert_eq!(server.kept_tip("w1", "fix-it").unwrap(), None);
    server.forget_held("w1").unwrap();
    let left = "refs/heads/main\nrefs/koyo/worktrees/w1/main\nrefs/koyo/worktrees/w2/x\n";
    assert_eq!(refs(&server), left);
}

#[test]
fn a_detached_container_counts_what_only_its_checked_out_commit_holds() {
    let hosts = Hosts::new();
    let (server, own, checkout) = a_container(&hosts);
    git(&checkout, &["checkout", "--quiet", "--detach"]);
    git(&checkout, &["commit", "--quiet", "--allow-empty", "-m", "d1"]);
    keep(&server, &checkout, None, true);
    let loss = own.inspect_kept_removal(&checkout, &server, "w1", false).unwrap();
    assert_eq!(loss.head, koyo_git::Head::Detached(commit(&checkout, "HEAD")));
    assert_eq!(loss.unmerged, 1, "fix-it, kept under the worktree's id, holds c1 and c2");
}

#[test]
fn a_move_into_cloud_keeps_its_files_in_its_own_repository_and_arrives_in_a_container_s() {
    let hosts = Hosts::new();
    let sent = hosts.mini.snapshot(&hosts.worktree, "m1", &[".env".to_owned()]).unwrap();
    let server = hosts.buildbox();
    let own = server.init_beside(&hosts.root.0.join("buildbox/moves/w1.git")).unwrap();
    hosts.send(&hosts.mini, &own, "m1");
    server.take_move(own.path(), "m1").unwrap();

    let moved = "refs/koyo/moves/m1/staged\nrefs/koyo/moves/m1/work\n";
    assert_eq!(refs(&server), moved);
    let secret = git(&hosts.worktree, &["hash-object", ".env"]);
    let objects = git(server.path(), &["cat-file", "--batch-all-objects", "--batch-check"]);
    assert!(!objects.contains(secret.trim()), "the server's repository has the file");
    let env = CarriedFile {
        path: ".env".to_owned(),
        bytes: b"ignored .env\n".to_vec(),
        executable: false,
    };
    assert_eq!(own.moved_files("m1").unwrap(), std::slice::from_ref(&env));
    assert_eq!(server.moved_files("m1").unwrap(), Vec::<CarriedFile>::new());

    let container = hosts.root.0.join("container/repo.git");
    let container = Repo::init_bare(&Place::Here, &container, None).unwrap();
    container.take_move(server.path(), "m1").unwrap();
    assert_eq!(refs(&container), moved);
    let checkout = hosts.root.0.join("container/work/app-fix-login");
    container.arrive(&sent, BRANCH, &checkout).unwrap();
    assert_eq!(status(&checkout), WORK);
    assert_eq!(write_files(&Place::Here, &checkout, &[env]).unwrap(), [".env"]);
    assert_eq!(read(&checkout, ".env"), "ignored .env\n");
    for repo in [&server, &container] {
        repo.forget_move("m1").unwrap();
        assert_eq!(git(repo.path(), &["for-each-ref", "refs/koyo/moves"]), "");
    }
}

#[test]
fn a_move_s_environment_is_made_from_its_work_and_keeps_none_of_it_once_made() {
    let hosts = Hosts::new();
    let checkout = &hosts.worktree;
    assert!(!environment_in(&Place::Here, checkout).unwrap());
    write(checkout, ".koyo/koyo.yml", "install: make\n");
    write(checkout, ".koyo/flake.nix", "{ }\n");
    assert!(environment_in(&Place::Here, checkout).unwrap());
    let sent = hosts.mini.snapshot(checkout, "m1", &[]).unwrap();
    let server = hosts.buildbox();
    hosts.send(&hosts.mini, &server, "m1");
    assert_eq!(server.environment_at(&sent.tip).unwrap(), None);
    let found = server.environment_at(&sent.work).unwrap().unwrap();
    assert_eq!(found.tree, commit(checkout, &format!("{}:.koyo", sent.work)));

    let folder = hosts.root.0.join("environment/repo.git");
    let environment = Repo::init_bare(&Place::Here, &folder, None).unwrap();
    let taken = environment.take_environment(server.path(), Kept::Move("m1")).unwrap();
    assert_eq!(taken, sent.work);
    let made_in = hosts.root.0.join("environment/work/app-env");
    environment.check_out_environment(&made_in).unwrap();
    assert_eq!(read(&made_in, ".koyo/koyo.yml"), "install: make\n");
    assert_eq!(read(&made_in, "untracked.txt"), "untracked\n");
    environment.remove_environment_checkout(&made_in).unwrap();
    environment.settle_environment(Kept::Move("m1")).unwrap();

    assert_eq!(commit(environment.path(), "refs/koyo/environment"), sent.tip);
    let untracked = git(checkout, &["hash-object", "untracked.txt"]);
    for work in [sent.work.as_str(), untracked.trim()] {
        let there = git_as_the_person(environment.path(), &["cat-file", "-e", work]);
        assert!(!there, "the environment keeps {work}");
    }
    assert!(git_as_the_person(environment.path(), &["cat-file", "-e", &sent.tip]));
}
