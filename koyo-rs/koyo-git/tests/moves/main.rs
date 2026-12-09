//! Moving a worktree between two hosts' repositories, made fresh for each test in the
//! workspace's `target/test-repos`: `mini`'s, a main checkout with a worktree on `fix-login` that
//! has work of every kind in it, and `buildbox`'s, which the test makes. Between the two, a
//! shell script is the connection: it hands its standard input and output to the test through
//! two named pipes, as a workspace connection hands them to the other host.

#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "a test fails loudly at the step that broke"
)]

#[path = "../common/mod.rs"]
mod common;

mod cloud;
mod environment;
mod hooks;
mod offered;
mod parked;
mod refusals;
mod send;

use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::fs::{File, OpenOptions};
use std::io::{BufRead as _, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::Command;

use common::git;
use koyo_git::{Arrival, MoveError, Place, Refusal, Repo};

const BRANCH: &str = "fix-login";
/// Where mini's repository fetches from: a forge that's never reached.
const ORIGIN: &str = "https://example.com/team/app.git";
/// mini's worktree's status, every kind of change in it.
const WORK: &str = "\
A  added.txt
 D deleted.txt
D  staged-deleted.txt
MM staged.txt
 M tracked.txt
?? sub/new.txt
?? untracked.txt
";
/// The files git ignores in mini's worktree.
const IGNORED: [&str; 3] = [".env", "node_modules/dep.js", "build/out.o"];

/// A folder of a test's own, removed when the test ends.
struct Scratch(PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The two hosts of a test.
struct Hosts {
    root: Scratch,
    /// mini's repository, `app`, a main checkout on `main`.
    mini: Repo,
    /// mini's worktree on `fix-login`: a commit of its own, then staged, changed, deleted, new
    /// and ignored files.
    worktree: PathBuf,
}

impl Hosts {
    fn new() -> Self {
        let root = Scratch(common::scratch("moves"));
        let app = root.0.join("mini/app");
        std::fs::create_dir_all(&app).unwrap();
        git(&app, &["init", "--quiet", "-b", "main"]);
        git(&app, &["remote", "add", "origin", ORIGIN]);
        write(&app, ".gitignore", "node_modules/\n.env\nbuild/\n");
        for file in [
            "tracked.txt",
            "staged.txt",
            "deleted.txt",
            "staged-deleted.txt",
        ] {
            write(&app, file, &format!("{file}\n"));
        }
        git(&app, &["add", "--all"]);
        git(&app, &["commit", "--quiet", "-m", "base"]);
        let worktree = root.0.join("mini/worktrees/app").join(BRANCH);
        let folder = worktree.to_str().unwrap();
        git(&app, &["worktree", "add", "--quiet", "-b", BRANCH, folder]);
        write(&worktree, "c1.txt", "c1\n");
        git(&worktree, &["add", "c1.txt"]);
        git(&worktree, &["commit", "--quiet", "-m", "c1"]);
        append(&worktree, "tracked.txt", "changed\n");
        append(&worktree, "staged.txt", "staged\n");
        git(&worktree, &["add", "staged.txt"]);
        append(&worktree, "staged.txt", "changed after staging\n");
        std::fs::remove_file(worktree.join("deleted.txt")).unwrap();
        git(&worktree, &["rm", "--quiet", "staged-deleted.txt"]);
        write(&worktree, "added.txt", "added\n");
        git(&worktree, &["add", "added.txt"]);
        write(&worktree, "untracked.txt", "untracked\n");
        write(&worktree, "sub/new.txt", "new\n");
        for file in IGNORED {
            write(&worktree, file, &format!("ignored {file}\n"));
        }
        assert_eq!(status(&worktree), WORK);
        Hosts {
            mini: Repo::open(&Place::Here, &app).unwrap(),
            root,
            worktree,
        }
    }

    /// buildbox's repository, with no checkout, made as a first arrival makes it.
    fn buildbox(&self) -> Repo {
        let folder = self.root.0.join("buildbox/repos/app.git");
        Repo::init_bare(&Place::Here, &folder, self.mini.remote_url().unwrap().as_deref()).unwrap()
    }

    /// Where the worktree arrives on buildbox.
    fn arriving(&self) -> PathBuf {
        self.root.0.join("buildbox/worktrees/app").join(BRANCH)
    }

    /// Sends the move `id`'s commits from `from` to `to`: `to` fetches through the pipe, whose
    /// other end `from` serves here, after the line in which the pipe says which protocol `to`
    /// asked for. Returns what `from` sent.
    fn send(&self, from: &Repo, to: &Repo, id: &str) -> Vec<u8> {
        self.serve(from, id, |pipe, args| to.fetch_move(id, pipe, args).unwrap())
    }

    /// Has `fetch` fetch through the pipe, given the program and its arguments, whose other end
    /// `from` serves here for the fetch `id`, as [`Hosts::send`] does. Returns what `from` sent.
    fn serve(&self, from: &Repo, id: &str, fetch: impl FnOnce(&Path, &[&OsStr])) -> Vec<u8> {
        let dir = self.root.0.join("pipes").join(id);
        std::fs::create_dir_all(&dir).unwrap();
        let (up, down) = (dir.join("up"), dir.join("down"));
        for fifo in [&up, &down] {
            assert!(Command::new("mkfifo").arg(fifo).status().unwrap().success());
        }
        let script = dir.join("pipe.sh");
        let lines = [
            "exec 3<&0",
            r#"{ printf '%s\n' "$GIT_PROTOCOL"; cat <&3; } > "$1/up" &"#,
            r#"exec cat < "$1/down""#,
        ];
        std::fs::write(&script, lines.join("\n")).unwrap();
        let from = from.clone();
        let source = std::thread::spawn(move || {
            let mut input = BufReader::new(File::open(up).unwrap());
            let mut asked = String::new();
            input.read_line(&mut asked).unwrap();
            let asked = asked.trim_end_matches('\n');
            let mut sent = Recorded {
                to: OpenOptions::new().write(true).open(down).unwrap(),
                bytes: Vec::new(),
            };
            let protocol = Some(asked).filter(|asked| !asked.is_empty());
            from.serve_fetch(protocol, input, &mut sent).unwrap();
            sent.bytes
        });
        fetch(Path::new("/bin/sh"), &[script.as_os_str(), dir.as_os_str()]);
        source.join().unwrap()
    }

    /// mini's worktree moved to buildbox, where it arrives for the first time, and mini's copy
    /// parked as `w1`; the move's refs removed on both once it has turned over.
    fn move_to_buildbox(&self) -> (Repo, Arrival) {
        let buildbox = self.buildbox();
        let sent = self.mini.snapshot(&self.worktree, "m1", &[]).unwrap();
        self.send(&self.mini, &buildbox, "m1");
        let arrival = buildbox.arrive(&sent, BRANCH, &self.arriving()).unwrap();
        self.mini.park("w1", &sent).unwrap();
        self.mini.forget_move("m1").unwrap();
        buildbox.forget_move("m1").unwrap();
        for repo in [&self.mini, &buildbox] {
            assert_eq!(git(repo.path(), &["for-each-ref", "refs/koyo/moves"]), "");
        }
        (buildbox, arrival)
    }
}

/// Work done on buildbox at `dir`: a commit of a new file, then a file changed and one deleted.
fn work_on_buildbox(dir: &Path) {
    write(dir, "from-buildbox.txt", "made on buildbox\n");
    git(dir, &["add", "from-buildbox.txt"]);
    git(
        dir,
        &[
            "commit",
            "--quiet",
            "-m",
            "at buildbox",
            "--",
            "from-buildbox.txt",
        ],
    );
    append(dir, "c1.txt", "changed on buildbox\n");
    std::fs::remove_file(dir.join("tracked.txt")).unwrap();
}

/// A writer that keeps a copy of what goes through it.
struct Recorded {
    to: File,
    bytes: Vec<u8>,
}

impl Write for Recorded {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        let written = self.to.write(buf)?;
        self.bytes.extend_from_slice(&buf[..written]);
        Ok(written)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.to.flush()
    }
}

/// What a person could see of a repository: its refs, its checkouts and, for each, what it has
/// checked out, its index file byte for byte, what that stages, its status and its files.
#[derive(Debug, PartialEq, Eq)]
struct Seen {
    refs: String,
    worktrees: String,
    checkouts: Vec<Checkout>,
}

#[derive(Debug, PartialEq, Eq)]
struct Checkout {
    head: String,
    index: Option<Vec<u8>>,
    staged: String,
    status: String,
    files: BTreeMap<PathBuf, String>,
}

impl Seen {
    /// What is seen but the bytes of each index, which a checkout gone forward and back again
    /// writes anew.
    fn without_index_bytes(mut self) -> Seen {
        for checkout in &mut self.checkouts {
            checkout.index = None;
        }
        self
    }
}

fn seen(repo: &Repo) -> Seen {
    let worktrees = repo.worktrees().unwrap();
    let checkouts = worktrees.iter().map(|worktree| {
        let dir = &worktree.path;
        let index = git(
            dir,
            &["rev-parse", "--path-format=absolute", "--git-path", "index"],
        );
        Checkout {
            head: git(dir, &["rev-parse", "--symbolic-full-name", "HEAD"]) + &commit(dir, "HEAD"),
            index: std::fs::read(index.trim()).ok(),
            staged: git(dir, &["ls-files", "--stage"]),
            status: status(dir),
            files: files(dir),
        }
    });
    Seen {
        refs: git(
            repo.path(),
            &["for-each-ref", "--format=%(refname) %(objectname)"],
        ),
        worktrees: git(repo.path(), &["worktree", "list", "--porcelain"]),
        checkouts: checkouts.collect(),
    }
}

/// Runs `attempt`, which must be refused, and checks that `repos` are as they were. Returns
/// what refused it.
fn refused<T: std::fmt::Debug>(
    repos: &[&Repo],
    attempt: impl FnOnce() -> Result<T, MoveError>,
) -> Refusal {
    let before: Vec<Seen> = repos.iter().map(|repo| seen(repo)).collect();
    let refusal = match attempt().unwrap_err() {
        MoveError::Refused(refusal) => refusal,
        MoveError::Failed(error) => panic!("failed rather than refused: {error}"),
    };
    for (repo, before) in repos.iter().zip(before) {
        assert!(
            seen(repo) == before,
            "{} changed though it was refused: {refusal:?}",
            repo.path().display()
        );
    }
    refusal
}

/// `git status` in `dir`, as `git status --porcelain=v1 -uall` prints it.
fn status(dir: &Path) -> String {
    git(
        dir,
        &["--no-optional-locks", "status", "--porcelain=v1", "-uall"],
    )
}

/// Every file in the folder `dir`, by its path there, but what is in its `.git`.
fn files(dir: &Path) -> BTreeMap<PathBuf, String> {
    let mut found = BTreeMap::new();
    let mut folders = vec![dir.to_owned()];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            if path == dir.join(".git") {
                continue;
            }
            if path.is_dir() {
                folders.push(path);
            } else {
                let text = String::from_utf8_lossy(&std::fs::read(&path).unwrap()).into_owned();
                found.insert(path.strip_prefix(dir).unwrap().to_owned(), text);
            }
        }
    }
    found
}

/// The files of `files` git ignores, as mini's worktree has them, and the rest.
fn ignored_and_not(
    files: BTreeMap<PathBuf, String>,
) -> (BTreeMap<PathBuf, String>, BTreeMap<PathBuf, String>) {
    files
        .into_iter()
        .partition(|(path, _)| IGNORED.iter().any(|ignored| path == Path::new(ignored)))
}

fn write(dir: &Path, file: &str, text: &str) {
    let path = dir.join(file);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

fn append(dir: &Path, file: &str, text: &str) {
    let mut opened = OpenOptions::new()
        .append(true)
        .open(dir.join(file))
        .unwrap();
    opened.write_all(text.as_bytes()).unwrap();
}

/// How many objects the pack in what a source `sent` holds: the count in the pack's header, in
/// the first packet on side band 1, each packet starting with its length in hex.
fn objects_sent(sent: &[u8]) -> u32 {
    let mut rest = sent;
    while let Some(length) = rest.get(..4) {
        let length = usize::from_str_radix(std::str::from_utf8(length).unwrap(), 16).unwrap();
        let (packet, after) = rest.split_at(length.max(4));
        if let Some(pack) = packet[4..].strip_prefix(b"\x01PACK") {
            return u32::from_be_bytes(pack[4..8].try_into().unwrap());
        }
        rest = after;
    }
    panic!("no pack was sent");
}

/// What `name` reads in `dir`.
fn read(dir: &Path, name: &str) -> String {
    std::fs::read_to_string(dir.join(name)).unwrap()
}

/// The commit `name` names in `dir`.
fn commit(dir: &Path, name: &str) -> String {
    git(dir, &["rev-parse", name]).trim().to_owned()
}

/// Runs git in `dir` with the person's hooks, as they'd run it, and says whether it succeeded.
fn git_as_the_person(dir: &Path, args: &[&str]) -> bool {
    Command::new("git")
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap()
        .status
        .success()
}
