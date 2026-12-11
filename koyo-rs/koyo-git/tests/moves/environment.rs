//! Setting up a project's environment (`docs/cloud.md` 4.2): git's empty tree, the environment of
//! a commit with no `.koyo/`; the tree of a checkout's `.koyo/` as it stands, which its panel
//! shows; Save's commit of it on the checkout's tip, kept for the server's repository to take,
//! then saved on its branch, the person's work left as it was; and the branch it's saved on, taken
//! into this Mac's repository as git allows.

use koyo_git::Signature;

use super::*;

#[test]
fn the_empty_tree_is_in_the_repository_s_own_hash() {
    let hosts = Hosts::new();
    let sha1 = "4b825dc642cb6eb9a060e54bf8d69288fbee4904";
    assert_eq!(hosts.mini.empty_tree().unwrap(), sha1);
    let folder = hosts.root.0.join("sha256");
    std::fs::create_dir_all(&folder).unwrap();
    git(&folder, &["init", "--quiet", "--object-format=sha256"]);
    let sha256 = Repo::open(&Place::Here, &folder).unwrap();
    let empty = "6ef19b41225c5369f1c104d45d8d85efa9b057b53b14b4b9b939dd74decc5321";
    assert_eq!(sha256.empty_tree().unwrap(), empty);
}

#[test]
fn the_environment_written_is_koyo_s_tree_as_it_stands_whatever_the_person_staged() {
    let hosts = Hosts::new();
    let checkout = &hosts.worktree;
    assert_eq!(hosts.mini.environment_written(checkout).unwrap(), None);
    write(checkout, ".koyo/flake.nix", "{ }\n");
    assert_eq!(hosts.mini.environment_written(checkout).unwrap(), None);
    write(checkout, ".koyo/koyo.yml", "install: make\n");
    git(checkout, &["add", ".koyo/flake.nix"]);
    write(checkout, ".koyo/flake.nix", "{ outputs = _: { }; }\n");
    let staged = status(checkout);

    let tree = hosts.mini.environment_written(checkout).unwrap().unwrap();
    let listed = git(checkout, &["ls-tree", "--name-only", &tree]);
    assert_eq!(listed, "flake.nix\nkoyo.yml\n");
    let blob = |name: &str| git(checkout, &["rev-parse", &format!("{tree}:{name}")]);
    assert_eq!(blob("flake.nix"), git(checkout, &["hash-object", ".koyo/flake.nix"]));
    assert_eq!(status(checkout), staged);
}

#[test]
fn the_environment_is_committed_on_the_tip_saved_on_its_branch_and_the_person_s_work_stays() {
    let hosts = Hosts::new();
    let checkout = &hosts.worktree;
    git(checkout, &["config", "user.name", ""]);
    write(checkout, ".koyo/koyo.yml", "install: make\n");
    write(checkout, ".koyo/flake.nix", "{ }\n");
    let (tip, before) = (commit(checkout, "HEAD"), status(checkout));
    let by = Signature {
        author: ("Ana Lima".into(), "ana@example.com".into()),
        committer: ("Ana Lima".into(), "ana@work.example".into()),
    };

    let made = (hosts.mini)
        .commit_environment(checkout, "Add Koyo environment", "e1", &by)
        .unwrap();
    assert_eq!(made.on, tip);
    assert_eq!(commit(checkout, "refs/koyo/bases/e1"), made.commit);
    assert_eq!(status(checkout), before);
    assert_eq!(commit(checkout, "HEAD"), tip);
    assert_eq!(commit(checkout, &format!("{}^", made.commit)), tip);
    let said = git(checkout, &["log", "-1", "--format=%an <%ae>%n%cn <%ce>%n%s", &made.commit]);
    let signed = "Ana Lima <ana@example.com>\nAna Lima <ana@work.example>\nAdd Koyo environment\n";
    assert_eq!(said, signed);
    let changed = git(checkout, &["diff", "--name-status", &tip, &made.commit]);
    assert_eq!(changed, "A\t.koyo/flake.nix\nA\t.koyo/koyo.yml\n");

    let buildbox = hosts.buildbox();
    hosts.serve(&hosts.mini, "e1", |pipe, args| {
        assert_eq!(buildbox.take_base_through((pipe, args), "e1").unwrap(), made.commit);
    });
    assert_eq!(commit(buildbox.path(), "refs/koyo/bases/e1"), made.commit);

    hosts.mini.save_environment(checkout, BRANCH, &made).unwrap();
    assert_eq!(commit(checkout, "HEAD"), made.commit);
    assert_eq!(status(checkout), WORK);
    let again = (hosts.mini)
        .commit_environment(checkout, "Add Koyo environment", "e2", &by)
        .unwrap();
    assert_eq!((&again.commit, &again.on), (&made.commit, &made.commit));

    let moved = hosts.mini.save_environment(checkout, BRANCH, &made).unwrap_err();
    let expected = format!("but expected {tip}");
    assert!(moved.message.contains(&expected), "{moved}");
    assert_eq!(commit(checkout, "HEAD"), made.commit);
}

#[test]
fn a_saved_branch_is_taken_as_git_allows_and_refused_in_its_words() {
    let hosts = Hosts::new();
    let app = hosts.mini.path();
    let on = |parent: &str, id: &str| {
        let made = git(app, &["commit-tree", "main^{tree}", "-p", parent, "-m", id]);
        git(app, &["update-ref", &format!("refs/koyo/bases/{id}"), made.trim()]);
        made.trim().to_owned()
    };
    let first = on("main", "s1");
    hosts.mini.take_branch("s1", "koyo/environment").unwrap();
    assert_eq!(commit(app, "koyo/environment"), first);
    let second = on(&first, "s2");
    hosts.mini.take_branch("s2", "koyo/environment").unwrap();
    assert_eq!(commit(app, "koyo/environment"), second);

    on(&first, "s3");
    let behind = hosts.mini.take_branch("s3", "koyo/environment").unwrap_err();
    assert!(behind.message.contains("[rejected]"), "{behind}");
    assert!(behind.message.ends_with("(non-fast-forward)"), "{behind}");
    assert_eq!(commit(app, "koyo/environment"), second);

    let tip = commit(app, BRANCH);
    on(&tip, "s4");
    let open = hosts.mini.take_branch("s4", BRANCH).unwrap_err();
    let refused = format!(
        "refusing to fetch into branch 'refs/heads/{BRANCH}' checked out at '{}'",
        hosts.worktree.display()
    );
    assert_eq!(open.message, refused);
    assert_eq!(commit(app, BRANCH), tip);
}

#[test]
fn a_checkout_s_lockfiles_are_the_files_it_tracks_of_their_names_at_any_depth() {
    let hosts = Hosts::new();
    let checkout = &hosts.worktree;
    write(checkout, "pnpm-lock.yaml", "lockfileVersion: '9.0'\n");
    write(checkout, "api/uv.lock", "version = 1\n");
    git(checkout, &["add", "pnpm-lock.yaml", "api/uv.lock"]);
    write(checkout, "web/package-lock.json", "{}\n");

    let names = ["package-lock.json", "pnpm-lock.yaml", "uv.lock"];
    let found = koyo_git::tracked_named(&Place::Here, checkout, &names).unwrap();
    assert_eq!(found, ["api/uv.lock", "pnpm-lock.yaml"]);
}

#[test]
fn a_checkout_s_own_compose_file_is_a_path_it_tracks_at_its_root() {
    let hosts = Hosts::new();
    let checkout = &hosts.worktree;
    write(checkout, "compose.yml", "services: {}\n");
    write(checkout, "web/compose.yaml", "services: {}\n");
    git(checkout, &["add", "compose.yml", "web/compose.yaml"]);
    write(checkout, "docker-compose.yml", "services: {}\n");

    let names = ["compose.yaml", "compose.yml", "docker-compose.yml"];
    let found = koyo_git::tracked(&Place::Here, checkout, &names).unwrap();
    assert_eq!(found, ["compose.yml"]);
}
