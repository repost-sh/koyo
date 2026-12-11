//! A saved environment's branch merged into the project's default branch on this Mac
//! (`docs/cloud.md` 4.2 step 6), against real repositories made fresh for each test: in the clean
//! checkout that has the branch, brought forward when it can be, else with a merge commit by whom
//! git says commits there; with no checkout of it, moved only when that's bringing it forward;
//! and otherwise refused, nothing changed, in git's words where git has them.

#![expect(
    clippy::unwrap_used,
    reason = "a test fails loudly at the step that broke"
)]

mod common;

use std::fs;
use std::path::{Path, PathBuf};

use common::git;
use koyo_git::{Merged, Place, Ref, Repo, Signature};

const BRANCH: &str = "koyo/environment";

/// A repository at `app` on `main`, its first commit's README, with `koyo/environment` a commit
/// after it adding `.koyo/koyo.yml`.
fn repository(kind: &str) -> (PathBuf, Repo) {
    let root = common::scratch(kind);
    let app = root.join("app");
    git(&root, &["init", "--quiet", "-b", "main", "app"]);
    write(&app, "README.md", "hello\n");
    git(&app, &["add", "."]);
    git(&app, &["commit", "--quiet", "-m", "first"]);
    git(&app, &["switch", "--quiet", "-c", BRANCH]);
    write(&app, ".koyo/koyo.yml", "install: pnpm install\n");
    git(&app, &["add", "."]);
    git(&app, &["commit", "--quiet", "-m", "Add Koyo environment"]);
    git(&app, &["switch", "--quiet", "main"]);
    let repo = Repo::open(&Place::Here, &app).unwrap();
    (app, repo)
}

fn write(dir: &Path, file: &str, text: &str) {
    let path = dir.join(file);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

fn tip(dir: &Path, name: &str) -> String {
    git(dir, &["rev-parse", name]).trim().to_owned()
}

fn by() -> Signature {
    Signature {
        author: ("Ana Lima".into(), "ana@example.com".into()),
        committer: ("Ana Lima".into(), "ana@work.example".into()),
    }
}

#[test]
fn checked_out_and_clean_main_is_brought_forward_when_it_can_be() {
    let (app, repo) = repository("merge-forward");
    let main = [Ref::Local("main".into())];
    assert!(repo.with_environment(&main).unwrap().is_empty(), "no .koyo/ on main yet");
    let merged = repo.merge_branch(BRANCH, "main", &by()).unwrap();
    assert_eq!(merged, Merged::Forward);
    assert_eq!(repo.with_environment(&main).unwrap(), main, "New Worktree from main finds it");
    assert_eq!(tip(&app, "main"), tip(&app, BRANCH));
    assert!(app.join(".koyo/koyo.yml").exists(), "the checkout has it");
    assert_eq!(git(&app, &["status", "--porcelain"]), "");
    assert_eq!(repo.merge_branch(BRANCH, "main", &by()).unwrap(), Merged::Already);
}

#[test]
fn checked_out_and_clean_main_that_moved_on_gets_a_merge_commit_by_whom_it_says() {
    let (app, repo) = repository("merge-commit");
    write(&app, "CHANGELOG.md", "since\n");
    git(&app, &["add", "."]);
    git(&app, &["commit", "--quiet", "-m", "Since"]);
    let (was, environment) = (tip(&app, "main"), tip(&app, BRANCH));
    let merged = repo.merge_branch(BRANCH, "main", &by()).unwrap();
    assert_eq!(merged, Merged::Commit);
    let parents = git(&app, &["log", "-1", "--format=%P", "main"]);
    assert_eq!(parents.trim(), format!("{was} {environment}"));
    let who = git(&app, &["log", "-1", "--format=%an <%ae>%n%cn <%ce>", "main"]);
    assert_eq!(who, "Ana Lima <ana@example.com>\nAna Lima <ana@work.example>\n");
    assert!(app.join(".koyo/koyo.yml").exists() && app.join("CHANGELOG.md").exists());
    assert_eq!(git(&app, &["status", "--porcelain"]), "");
}

#[test]
fn main_checked_out_nowhere_is_moved_only_when_that_brings_it_forward() {
    let (app, repo) = repository("merge-elsewhere");
    git(&app, &["switch", "--quiet", "-c", "work"]);
    let merged = repo.merge_branch(BRANCH, "main", &by()).unwrap();
    assert_eq!(merged, Merged::Forward);
    assert_eq!(tip(&app, "main"), tip(&app, BRANCH));
    assert_eq!(git(&app, &["branch", "--show-current"]), "work\n", "the checkout stays");

    let (app, repo) = repository("merge-elsewhere-moved");
    write(&app, "CHANGELOG.md", "since\n");
    git(&app, &["add", "."]);
    git(&app, &["commit", "--quiet", "-m", "Since"]);
    git(&app, &["switch", "--quiet", "-c", "work"]);
    let was = tip(&app, "main");
    let refused = repo.merge_branch(BRANCH, "main", &by()).unwrap_err();
    assert_eq!(
        refused.message,
        "main has commits koyo/environment lacks, and no checkout here has main to merge them in"
    );
    assert_eq!(tip(&app, "main"), was, "nothing changed");
}

#[test]
fn a_checkout_of_main_with_changes_or_a_merge_that_conflicts_is_refused_changing_nothing() {
    let (app, repo) = repository("merge-dirty");
    write(&app, "README.md", "changed\n");
    let was = tip(&app, "main");
    let refused = repo.merge_branch(BRANCH, "main", &by()).unwrap_err();
    assert_eq!(refused.message, format!("{} has changes not committed", app.display()));
    assert_eq!(tip(&app, "main"), was);
    assert_eq!(git(&app, &["status", "--porcelain"]), " M README.md\n");

    let (app, repo) = repository("merge-conflict");
    write(&app, ".koyo/koyo.yml", "install: npm ci\n");
    git(&app, &["add", "."]);
    git(&app, &["commit", "--quiet", "-m", "Mine"]);
    let was = tip(&app, "main");
    let refused = repo.merge_branch(BRANCH, "main", &by()).unwrap_err();
    let said = "CONFLICT (add/add): Merge conflict in .koyo/koyo.yml";
    assert_eq!(refused.message, said, "in git's words");
    assert_eq!(tip(&app, "main"), was);
    assert_eq!(git(&app, &["status", "--porcelain"]), "");
    assert_eq!(fs::read_to_string(app.join(".koyo/koyo.yml")).unwrap(), "install: npm ci\n");
}
