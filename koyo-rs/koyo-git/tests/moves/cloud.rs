//! A new worktree in Cloud (`docs/cloud.md` 3.5): the bases with an environment, the ignored files
//! of the main checkout taken along into a repository of the making's own, the server's taking
//! the base alone, and the checkout made in a container's repository at its own folder.

use koyo_git::{CarriedFile, NewWorktree, Ref, Start, write_files};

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
