//! The ignored files a worktree's first arrival on a host brings along (`docs/hosts.md` 4.4,
//! step 7 of 4.3): those the person kept ticked, committed at the source as one more commit of
//! the move, whose tree holds just them, so they travel in the same fetch as the snapshot; and
//! written out of that tree at the destination where they were, never over a file that is there.
//!
//! A new worktree in Cloud takes the ignored files of the project's main checkout along the same
//! way (`docs/cloud.md` C7), committed under a ref of the fetch of its base. On the server they
//! reach a repository of the worktree's making's own, never the project's shared one, and are
//! read out of it and written into the worktree's container ([`write_files`]); so do those a move
//! into Cloud carries, through a repository of the move's own (3.6).

use std::collections::BTreeSet;
use std::io::Write as _;
use std::os::unix::fs::OpenOptionsExt as _;
use std::path::{Path, PathBuf};

use koyo_place::Place;

use crate::command::{GitError, Result, spelled};
use crate::files;
use crate::hookless::Hookless;
use crate::snapshot::{OwnIndex, commit, move_refs};
use crate::Repo;

/// A carried file, read out of the commit that carried it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CarriedFile {
    /// Its path in the checkout it came from.
    pub path: String,
    pub bytes: Vec<u8>,
    /// Whether git keeps it executable.
    pub executable: bool,
}

/// Commits `files`, files git ignores in the worktree at `worktree` of the repository at
/// `repository`, by their paths there, as a tree that holds just them, and keeps the commit under
/// the refs of the move `id`, to be fetched with the move's snapshot ([`Repo::fetch_move`]) and
/// written out on its first arrival ([`Repo::write_carried`]). Nothing is kept when there are no
/// files.
pub(crate) fn carry(
    hookless: &Hookless,
    (repository, worktree): (&Path, &Path),
    id: &str,
    files: &[String],
) -> Result<()> {
    keep_carried(hookless, (repository, worktree), &carried_ref(id), files)
}

/// Commits `files`, files git ignores in the worktree at `worktree` of the repository at
/// `repository`, as a tree that holds just them, and keeps the commit under `kept`. Nothing is
/// kept when there are no files.
fn keep_carried(
    hookless: &Hookless,
    (repository, worktree): (&Path, &Path),
    kept: &str,
    files: &[String],
) -> Result<()> {
    if files.is_empty() {
        return Ok(());
    }
    let own = OwnIndex::empty(hookless, worktree, &index_of(hookless, worktree)?);
    own.git(hookless)?
        .env("GIT_LITERAL_PATHSPECS", "1")
        .args(["add", "--force", "--"])
        .args(files)
        .run()?;
    let tree = own.git(hookless)?.arg("write-tree").read()?;
    let carried = commit(
        hookless,
        worktree,
        tree.trim(),
        None,
        "The ignored files that came along.",
    )?;
    hookless
        .git(repository)?
        .args(["update-ref", kept, &carried, ""])
        .run()
}

impl Repo {
    /// Writes the files the move `id` carried ([`Repo::carry`]), fetched here, into the
    /// worktree at `folder`, each where it was in the worktree it came from, but none where a
    /// file or folder is already: those stay as they are. Nothing when the move carried none.
    pub fn write_carried(&self, folder: &Path, id: &str) -> Result<()> {
        let hookless = Hookless::read(&self.place, &self.path)?;
        let tree = format!("{}^{{tree}}", carried_ref(id));
        let Some(tree) = hookless
            .git(&self.path)?
            .args(["rev-parse", "--verify", "--quiet", &tree])
            .find()?
        else {
            return Ok(());
        };
        let tree = tree.trim();
        let listed = hookless
            .git(&self.path)?
            .args(["ls-tree", "-r", "-z", "--name-only", tree])
            .read()?;
        let carried: Vec<&str> = crate::command::nul_fields(&listed)
            .filter(|path| !path.is_empty())
            .collect();
        let there = files::kinds(&self.place, folder, &carried)?;
        let free: Vec<&str> = (carried.into_iter().zip(there))
            .filter_map(|(path, there)| there.is_none().then_some(path))
            .collect();
        if free.is_empty() {
            return Ok(());
        }
        let own = OwnIndex::empty(&hookless, folder, &index_of(&hookless, folder)?);
        own.git(&hookless)?.args(["read-tree", tree]).run()?;
        own.git(&hookless)?
            .args(["checkout-index", "--"])
            .args(free)
            .run()
    }
}

/// Where the move `id` keeps the commit of the ignored files it carries.
pub(crate) fn carried_ref(id: &str) -> String {
    format!("{}/files", move_refs(id))
}

/// Where the fetch `id` of a new worktree's base keeps the commit of the ignored files it takes
/// along, on both hosts.
pub(crate) fn sent_ref(id: &str) -> String {
    format!("refs/koyo/carried/{id}")
}

impl Repo {
    /// Commits `files`, files git ignores in the checkout `worktree` of this repository, as a
    /// tree that holds just them, under the ref of the fetch `id` of a new worktree's base, to
    /// be fetched with it ([`Repo::fetch_base_through`]). Nothing is kept when there are no
    /// files.
    pub fn carry_sent(&self, worktree: &Path, id: &str, files: &[String]) -> Result<()> {
        let hookless = Hookless::read(&self.place, &self.path)?;
        keep_carried(&hookless, (&self.path, worktree), &sent_ref(id), files)
    }

    /// Lets go of the files the fetch `id` took along ([`Repo::carry_sent`]), if it took any.
    pub fn forget_sent(&self, id: &str) -> Result<()> {
        let hookless = Hookless::read(&self.place, &self.path)?;
        let kept = sent_ref(id);
        let there = (hookless.git(&self.path)?)
            .args(["rev-parse", "--verify", "--quiet", &kept])
            .find()?;
        if there.is_none() {
            return Ok(());
        }
        hookless
            .git(&self.path)?
            .args(["update-ref", "-d", &kept])
            .run()
    }

    /// The files the fetch `id` took along, fetched into this repository, each with what it
    /// holds; none when it took none.
    pub fn sent_files(&self, id: &str) -> Result<Vec<CarriedFile>> {
        self.files_under(&sent_ref(id))
    }

    /// The files the move `id` carried ([`Repo::snapshot`]), fetched into this repository, each
    /// with what it holds; none when it carried none.
    pub fn moved_files(&self, id: &str) -> Result<Vec<CarriedFile>> {
        self.files_under(&carried_ref(id))
    }

    /// The files of the commit `kept` names, each with what it holds; none when there's no such
    /// ref.
    fn files_under(&self, kept: &str) -> Result<Vec<CarriedFile>> {
        let hookless = Hookless::read(&self.place, &self.path)?;
        let tree = format!("{kept}^{{tree}}");
        let Some(tree) = (hookless.git(&self.path)?)
            .args(["rev-parse", "--verify", "--quiet", &tree])
            .find()?
        else {
            return Ok(Vec::new());
        };
        let listed = (hookless.git(&self.path)?)
            .args(["ls-tree", "-r", "-z", tree.trim()])
            .read()?;
        let entries = crate::command::nul_fields(&listed)
            .filter(|entry| !entry.is_empty())
            .map(entry)
            .collect::<Result<Vec<_>>>()?;
        let mut asked = String::new();
        for (_, blob, _) in &entries {
            asked.push_str(blob);
            asked.push('\n');
        }
        let mut contents = Vec::new();
        (hookless.git(&self.path)?)
            .args(["cat-file", "--batch"])
            .serve(asked.as_bytes(), &mut contents)?;
        let mut contents = &contents[..];
        entries
            .into_iter()
            .map(|(path, _, executable)| {
                let (bytes, rest) = blob(contents)?;
                contents = rest;
                Ok(CarriedFile {
                    path,
                    bytes: bytes.to_vec(),
                    executable,
                })
            })
            .collect()
    }
}

/// An entry `ls-tree` listed: its path, its blob, and whether it's executable.
fn entry(listed: &str) -> Result<(String, String, bool)> {
    let unread = || GitError::refused(format!("Git listed {listed:?}."));
    let (described, path) = listed.split_once('\t').ok_or_else(unread)?;
    let mut fields = described.split(' ');
    let (Some(mode), Some(_), Some(blob)) = (fields.next(), fields.next(), fields.next()) else {
        return Err(unread());
    };
    Ok((path.to_owned(), blob.to_owned(), mode == "100755"))
}

/// The first object `cat-file --batch` printed in `printed`, `<id> <type> <size>`, its bytes and
/// a newline, and what follows it.
fn blob(printed: &[u8]) -> Result<(&[u8], &[u8])> {
    let unread = || GitError::refused("Git printed an object that doesn't read.");
    let header = printed.iter().position(|byte| *byte == b'\n').ok_or_else(unread)?;
    let described = String::from_utf8_lossy(&printed[..header]);
    let size: usize = (described.rsplit(' ').next())
        .and_then(|size| size.parse().ok())
        .ok_or_else(unread)?;
    let start = header + 1;
    let bytes = printed.get(start..start + size).ok_or_else(unread)?;
    let rest = printed.get(start + size + 1..).ok_or_else(unread)?;
    Ok((bytes, rest))
}

/// Writes `carried` into the checkout at `folder`, in `place`, each where it was in the checkout
/// it came from, its folders made first, but none where a file or folder is already: those stay
/// as they are. The paths written.
pub fn write_files(place: &Place, folder: &Path, carried: &[CarriedFile]) -> Result<Vec<String>> {
    let folders: BTreeSet<PathBuf> = (carried.iter())
        .filter_map(|file| Some(folder.join(&file.path).parent()?.to_owned()))
        .collect();
    for made in &folders {
        files::make_folders(place, made)?;
    }
    let paths: Vec<&str> = carried.iter().map(|file| file.path.as_str()).collect();
    let there = files::kinds(place, folder, &paths)?;
    let mut written = Vec::new();
    for (file, there) in carried.iter().zip(there) {
        if there.is_some() {
            continue;
        }
        let path = folder.join(&file.path);
        let mode = if file.executable { 0o755 } else { 0o644 };
        write(place, &path, &file.bytes, mode).map_err(|error| {
            GitError::refused(format!("Could not write {}: {error}", path.display()))
        })?;
        written.push(file.path.clone());
    }
    Ok(written)
}

/// Writes `bytes` to the new file `path`, in `place`, with `mode`.
fn write(place: &Place, path: &Path, bytes: &[u8], mode: u32) -> std::result::Result<(), String> {
    match place {
        Place::Here => {
            let mut file = std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(mode)
                .open(path)
                .map_err(|error| error.to_string())?;
            file.write_all(bytes).map_err(|error| error.to_string())
        }
        Place::Container(container) => (container.write(&spelled(path), bytes, mode))
            .map_err(|error| error.to_string()),
    }
}

/// The index file of the checkout at `worktree`, which an index of Koyo's own goes beside.
pub(crate) fn index_of(hookless: &Hookless, worktree: &Path) -> Result<PathBuf> {
    let index = hookless
        .git(worktree)?
        .args(["rev-parse", "--path-format=absolute", "--git-path", "index"])
        .read()?;
    Ok(PathBuf::from(index.trim_end_matches('\n')))
}
