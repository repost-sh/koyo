//! A checkout's changes against real repositories, made fresh for each test in the workspace's
//! `target/test-repos`.

#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "a test fails loudly at the step that broke"
)]

mod common;

use std::path::PathBuf;

use koyo_git::{Change, Checkout, Status};

/// A repository with `files` committed, removed again when the test ends.
struct Fixture {
    root: PathBuf,
}

impl Fixture {
    fn new(files: &[(&str, &str)]) -> Self {
        let fixture = Fixture::unborn();
        for (path, text) in files {
            fixture.write(path, text);
        }
        if !files.is_empty() {
            fixture.git(&["add", "-A"]);
            fixture.git(&["commit", "-m", "start"]);
        }
        fixture
    }

    /// A repository without a commit.
    fn unborn() -> Self {
        let fixture = Fixture {
            root: common::scratch("changes"),
        };
        fixture.git(&["init", "-b", "main"]);
        fixture
    }

    fn write(&self, path: &str, text: impl AsRef<[u8]>) {
        let path = self.root.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    fn remove(&self, path: &str) {
        std::fs::remove_file(self.root.join(path)).unwrap();
    }

    fn git(&self, args: &[&str]) {
        common::git(&self.root, args);
    }

    fn changes(&self) -> Vec<Change> {
        Checkout::open(&self.root).unwrap().changes().unwrap()
    }

    /// The lines added to and removed from the file at `path`.
    fn counts(&self, path: &str) -> (u32, u32) {
        let checkout = Checkout::open(&self.root).unwrap();
        let change = checkout
            .changes()
            .unwrap()
            .into_iter()
            .find(|change| change.path == path)
            .unwrap_or_else(|| panic!("{path} isn't changed"));
        let counted = checkout.line_counts(&[change]).remove(0);
        (counted.added, counted.removed)
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn staged(path: &str, status: Status) -> Change {
    Change {
        path: path.into(),
        status,
        staged: true,
    }
}

fn unstaged(path: &str, status: Status) -> Change {
    Change {
        path: path.into(),
        status,
        staged: false,
    }
}

#[test]
fn a_clean_checkout_has_no_changes() {
    let fixture = Fixture::new(&[("README.md", "hello\n")]);
    assert!(fixture.changes().is_empty());
}

#[test]
fn staged_changes_come_first_then_the_rest_by_path() {
    let fixture = Fixture::new(&[
        ("README.md", "hello\n"),
        ("src/lib.rs", "fn a() {}\n"),
        ("old.txt", "going\n"),
    ]);
    fixture.write("README.md", "hello\nworld\n");
    fixture.write("src/new.rs", "fn b() {}\n");
    fixture.write("staged.rs", "fn c() {}\n");
    fixture.git(&["add", "staged.rs"]);
    fixture.remove("old.txt");
    assert_eq!(
        fixture.changes(),
        [
            staged("staged.rs", Status::Added),
            unstaged("README.md", Status::Modified),
            unstaged("old.txt", Status::Deleted),
            unstaged("src/new.rs", Status::Untracked),
        ]
    );
}

#[test]
fn ignored_files_are_left_out() {
    let fixture = Fixture::new(&[(".gitignore", "target/\n.env\n"), ("a.txt", "a\n")]);
    fixture.write("target/debug/app", "binary");
    fixture.write(".env", "SECRET=1");
    assert!(fixture.changes().is_empty());
}

#[test]
fn a_change_staged_then_undone_on_disk_shows_on_both_sides() {
    let fixture = Fixture::new(&[("a.txt", "a\n")]);
    fixture.write("a.txt", "b\n");
    fixture.git(&["add", "a.txt"]);
    fixture.write("a.txt", "a\n");
    fixture.write("gone.txt", "x\n");
    fixture.git(&["add", "gone.txt"]);
    fixture.remove("gone.txt");
    assert_eq!(
        fixture.changes(),
        [
            staged("a.txt", Status::Modified),
            staged("gone.txt", Status::Added),
            unstaged("a.txt", Status::Modified),
            unstaged("gone.txt", Status::Deleted),
        ]
    );
}

#[test]
fn a_partly_staged_file_counts_each_part_on_its_side() {
    let fixture = Fixture::new(&[("a.txt", "one\ntwo\nthree\n")]);
    fixture.write("a.txt", "ONE\ntwo\nthree\n");
    fixture.git(&["add", "a.txt"]);
    fixture.write("a.txt", "ONE\ntwo\nTHREE\nfour\n");
    let checkout = Checkout::open(&fixture.root).unwrap();
    let counted = checkout.line_counts(&checkout.changes().unwrap());
    let sides: Vec<_> = counted
        .iter()
        .map(|counts| (counts.change.staged, counts.added, counts.removed))
        .collect();
    assert_eq!(sides, [(true, 1, 1), (false, 2, 1)]);
}

#[test]
fn a_mode_change_alone_is_still_a_change() {
    let fixture = Fixture::new(&[("run.sh", "echo hi\n")]);
    fixture.git(&["update-index", "--chmod=+x", "run.sh"]);
    fixture.git(&["commit", "-m", "executable"]);
    fixture.git(&["update-index", "--chmod=-x", "run.sh"]);
    let checkout = Checkout::open(&fixture.root).unwrap();
    let counted = checkout.line_counts(&checkout.changes().unwrap());
    assert_eq!(counted.len(), 1, "{counted:?}");
}

#[test]
fn a_moved_file_is_a_rename_staged_or_not() {
    let fixture = Fixture::new(&[
        ("src/old.rs", "fn one() {}\nfn two() {}\nfn three() {}\n"),
        ("staged/before.rs", "fn four() {}\nfn five() {}\n"),
    ]);
    std::fs::rename(
        fixture.root.join("src/old.rs"),
        fixture.root.join("src/new.rs"),
    )
    .unwrap();
    fixture.git(&["mv", "staged/before.rs", "staged/after.rs"]);
    assert_eq!(
        fixture.changes(),
        [
            staged(
                "staged/after.rs",
                Status::Renamed {
                    from: "staged/before.rs".into()
                }
            ),
            unstaged(
                "src/new.rs",
                Status::Renamed {
                    from: "src/old.rs".into()
                }
            ),
        ]
    );
    assert_eq!(fixture.counts("src/new.rs"), (0, 0));
}

#[test]
fn lines_added_and_removed_are_counted_as_git_counts_them() {
    let fixture = Fixture::new(&[("a.txt", "one\ntwo\nthree\nfour\n")]);
    fixture.write("a.txt", "one\n2\nthree\nfour\nfive\n");
    assert_eq!(fixture.counts("a.txt"), (2, 1));
}

#[test]
fn an_added_or_deleted_file_counts_every_line_on_its_side() {
    let fixture = Fixture::new(&[("gone.txt", "a\nb\n")]);
    fixture.remove("gone.txt");
    fixture.write("new.txt", "c\n");
    assert_eq!(fixture.counts("gone.txt"), (0, 2));
    assert_eq!(fixture.counts("new.txt"), (1, 0));
}

#[test]
fn line_endings_and_a_missing_last_newline_stay_out_of_the_counts() {
    let fixture = Fixture::new(&[("dos.txt", "a\r\nb\r\n")]);
    fixture.write("dos.txt", "a\nb\nc");
    assert_eq!(fixture.counts("dos.txt"), (1, 0));
}

#[test]
fn binary_and_huge_files_count_no_lines() {
    let fixture = Fixture::new(&[("logo.png", "")]);
    fixture.write("logo.png", [0x89, b'P', b'N', b'G', 0, 0, 1, 2]);
    fixture.write("huge.txt", "line\n".repeat(2 << 20));
    assert_eq!(fixture.counts("logo.png"), (0, 0));
    assert_eq!(fixture.counts("huge.txt"), (0, 0));
}

#[test]
fn before_the_first_commit_everything_is_untracked() {
    let fixture = Fixture::unborn();
    fixture.write("a.txt", "a\n");
    assert_eq!(fixture.changes(), [unstaged("a.txt", Status::Untracked)]);
    assert_eq!(fixture.counts("a.txt"), (1, 0));
}

#[test]
fn many_files_are_counted_in_their_order() {
    let files: Vec<(String, String)> = (0..64)
        .map(|n| (format!("f{n:02}.txt"), format!("{n}\n")))
        .collect();
    let committed: Vec<(&str, &str)> = files
        .iter()
        .map(|(path, text)| (path.as_str(), text.as_str()))
        .collect();
    let fixture = Fixture::new(&committed);
    for (path, _) in &files {
        fixture.write(path, "changed\n");
    }
    let checkout = Checkout::open(&fixture.root).unwrap();
    let changes = checkout.changes().unwrap();
    let counted = checkout.line_counts(&changes);
    let order: Vec<&Change> = counted.iter().map(|counts| &counts.change).collect();
    assert_eq!(order, changes.iter().collect::<Vec<_>>());
    assert!(
        counted
            .iter()
            .all(|counts| (counts.added, counts.removed) == (1, 1))
    );
}
