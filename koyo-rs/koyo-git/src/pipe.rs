//! Commits sent from one host's repository to another's over a connection Koyo makes
//! (`docs/hosts.md` H8): a move's, or the base of a new worktree made on a host other than the one
//! its base is read on (6.4). The receiving host fetches from the sending one, so git's own
//! negotiation finds what the two have in common and only what the receiving host lacks is sent.
//! The fetch reaches the sending host through a program that is the connection, by git's `ext::`
//! transport, and the sending host serves it on the byte stream that program's other end hands
//! it, where its repository is. The fetch runs on this machine alone: a server's own repository
//! takes a move's or a base's commits, and a container fetches them from it (`docs/cloud.md` 3.2),
//! as the program a fetch runs can't reach the service from inside one (C8).

//!
//! A new worktree in Cloud takes ignored files along with its base (`docs/cloud.md` C7, E2):
//! they're fetched with it into a repository of the worktree's making's own on the server, which
//! reads the project's repository's objects as its own, so only what the server lacks comes over;
//! the project's repository then takes the base alone from it. A move into Cloud that carries
//! ignored files fetches them the same way, into a repository of the move's own, and the
//! project's repository takes the rest of the move from it; the container's repository takes the
//! move from the project's (3.6).
//!
//! The server's repository keeps the branches of every container of the project (3.2): it
//! fetches them from the container's own repository through `koyo container exec`, which serves
//! the fetch from inside it, and prunes those the container no longer has.

use std::ffi::{OsStr, OsString};
use std::io::{Read, Write};
use std::os::unix::ffi::{OsStrExt as _, OsStringExt as _};
use std::path::{Path, PathBuf};

use koyo_place::Place;

use crate::carry::{carried_ref, sent_ref};
use crate::command::{Git, GitError, Result, spelled};
use crate::hookless::Hookless;
use crate::remove::{held_head, kept_branch};
use crate::snapshot::move_refs;
use crate::{Ref, Repo};

/// The ref the base of a new worktree is fetched under, for the fetch `id`.
pub(crate) fn base_ref(id: &str) -> String {
    format!("refs/koyo/bases/{id}")
}

/// What a fetch asks the source's git to speak, the variable and its value: protocol 2, whose
/// ref listing names only the refs asked for. A pipe whose program doesn't hand the other end
/// its own environment, as `koyo container exec` doesn't, gives it this.
pub const PROTOCOL: (&str, &str) = ("GIT_PROTOCOL", "version=2");

impl Repo {
    /// Serves a fetch from this repository on a connection: what the fetching side sends is read
    /// from `input` and what git answers is written to `output`, until the fetch is done and
    /// `input` ends. `protocol` is the `GIT_PROTOCOL` the fetching side asked for, which
    /// [`Repo::fetch_move`] hands its pipe.
    pub fn serve_fetch(
        &self,
        protocol: Option<&str>,
        input: impl Read + Send,
        output: impl Write + Send,
    ) -> Result<()> {
        let upload = Hookless::read(&self.place, &self.path)?.git(&self.path)?;
        let upload = match protocol {
            Some(protocol) => upload.env(PROTOCOL.0, protocol),
            None => upload,
        };
        upload
            .arg("upload-pack")
            .arg(&self.path)
            .serve(input, output)
    }

    /// Fetches the commits of the move `id` into this repository, under the move's refs here,
    /// from a repository that serves the fetch ([`Repo::serve_fetch`]) at the other end of
    /// `pipe`: a program, with its arguments, whose standard input and output are the
    /// connection. It starts with `GIT_PROTOCOL` set to what it is to hand the other end.
    pub fn fetch_move(&self, id: &str, pipe: &Path, args: &[&OsStr]) -> Result<()> {
        let refs = move_refs(id);
        self.fetch_through(pipe, args, &[format!("{refs}/*:{refs}/*")])
    }

    /// Fetches the commits of the move `id` from the repository at `from`, where this one is,
    /// under the move's refs here, but the ignored files it carried, which never leave the
    /// repository of the move's own they reached: a server's repository's, from that one, and a
    /// container's, from the server's.
    pub fn take_move(&self, from: &Path, id: &str) -> Result<()> {
        let refs = move_refs(id);
        Hookless::read(&self.place, &self.path)?
            .git(&self.path)?
            .args(["fetch", "--quiet", "--no-tags", "--no-write-fetch-head", "--no-auto-gc"])
            .arg(spelled(from))
            .args([format!("+{refs}/*:{refs}/*"), format!("^{}", carried_ref(id))])
            .run()
    }

    /// Fetches `branch` from a repository that serves the fetch ([`Repo::serve_fetch`]) at the
    /// other end of `pipe`, run with `args`, under a ref of the fetch `id` here, which no branch
    /// of this repository is: the base of a new worktree, read on another host, as it is there;
    /// with the ignored files it takes along ([`Repo::carry_sent`]) when `with_files`. Its tip,
    /// which [`Repo::create_worktree_at`] makes the worktree from; the ref goes with
    /// [`Repo::forget_base`].
    pub fn fetch_base_through(
        &self,
        branch: &Ref,
        id: &str,
        (pipe, args): (&Path, &[&OsStr]),
        with_files: bool,
    ) -> Result<String> {
        let base = base_ref(id);
        let mut refspecs = vec![format!("{}:{base}", branch.full())];
        if with_files {
            let sent = sent_ref(id);
            refspecs.push(format!("{sent}:{sent}"));
        }
        self.fetch_through(pipe, args, &refspecs)?;
        self.base(id)
    }

    /// Keeps `branch`, of this repository, under the ref of the fetch `id`, as a base fetched
    /// from another host is kept ([`Repo::fetch_base_through`]): a remote branch brought up to
    /// date first, as a new worktree's base is, where it can be. Its tip.
    pub fn keep_base(&self, branch: &Ref, id: &str) -> Result<String> {
        self.fetch_branch(branch)?;
        let hookless = Hookless::read(&self.place, &self.path)?;
        hookless
            .git(&self.path)?
            .args(["update-ref", &base_ref(id), &branch.full(), ""])
            .run()?;
        self.base(id)
    }

    /// Fetches the base of the fetch `id` from the repository at `from`, where this one is, under
    /// the same ref here: the base a server's repository has, into a container's, or one a
    /// worktree's making fetched into its own repository, into the server's. Its tip.
    pub fn take_base(&self, from: &Path, id: &str) -> Result<String> {
        let base = base_ref(id);
        Hookless::read(&self.place, &self.path)?
            .git(&self.path)?
            .args(["fetch", "--quiet", "--no-tags", "--no-write-fetch-head", "--no-auto-gc"])
            .arg(spelled(from))
            .arg(format!("+{base}:{base}"))
            .run()?;
        self.base(id)
    }

    /// Fetches the base the fetch `id` keeps in a repository that serves the fetch at the other
    /// end of `pipe`, run with `args`, under the same ref here: a saved environment's commit
    /// ([`Repo::commit_environment`]), from the container it was committed in, into the server's
    /// repository. Its tip; the ref goes with [`Repo::forget_base`].
    pub fn take_base_through(&self, (pipe, args): (&Path, &[&OsStr]), id: &str) -> Result<String> {
        let base = base_ref(id);
        self.fetch_through(pipe, args, &[format!("+{base}:{base}")])?;
        self.base(id)
    }

    /// The tip kept under the ref of the fetch `id`.
    fn base(&self, id: &str) -> Result<String> {
        let tip = Hookless::read(&self.place, &self.path)?
            .git(&self.path)?
            .args(["rev-parse", "--verify"])
            .arg(base_ref(id))
            .read()?;
        Ok(tip.trim().to_owned())
    }

    /// Lets go of the base [`Repo::fetch_base_through`] fetched for the fetch `id`.
    pub fn forget_base(&self, id: &str) -> Result<()> {
        Hookless::read(&self.place, &self.path)?
            .git(&self.path)?
            .args(["update-ref", "-d", &base_ref(id)])
            .run()
    }

    /// Makes a repository with no checkout at `folder`, on this machine, that reads this one's
    /// objects as its own (`objects/info/alternates`), so a fetch into it brings only what
    /// neither has: a worktree's making's own, which the files it takes along are fetched into.
    pub fn init_beside(&self, folder: &Path) -> Result<Repo> {
        let objects = (self.git()?)
            .args(["rev-parse", "--path-format=absolute", "--git-common-dir"])
            .read()?;
        let objects = PathBuf::from(objects.trim_end_matches('\n')).join("objects");
        let repo = Repo::init_bare(&Place::Here, folder, None)?;
        let alternates = repo.path.join("objects").join("info").join("alternates");
        let line = format!("{}\n", objects.display());
        std::fs::write(&alternates, line).map_err(|error| {
            GitError::refused(format!(
                "Could not write {}: {error}",
                alternates.display()
            ))
        })?;
        Ok(repo)
    }

    /// Fetches what `refspecs` name from a repository that serves it at the other end of `pipe`,
    /// run with `args`, all at once, and prunes the refs here they lead to that the other end no
    /// longer has: a worktree's container's branches, into the server's repository of its
    /// project, from its own (`docs/cloud.md` 3.2).
    pub fn fetch_from(&self, (pipe, args): (&Path, &[&OsStr]), refspecs: &[String]) -> Result<()> {
        let fetch = self.fetching()?.arg("--prune");
        fetch.arg(ext_address(pipe, args)).args(refspecs).run()
    }

    /// Fetches the branches of the container of the worktree `id` into this repository, a
    /// server's, from the container's own, which serves the fetch at the other end of `pipe`,
    /// run with `args`: every one under the worktree's id, and `as_itself`, its
    /// current one while no other worktree on the server has it checked out, as itself too; and,
    /// when `holding`, the commit it has checked out, as its removal is counted.
    /// Those it no longer has go from under its id.
    pub fn fetch_kept(
        &self,
        pipe: (&Path, &[&OsStr]),
        id: &str,
        as_itself: Option<&str>,
        holding: bool,
    ) -> Result<()> {
        let mut refspecs = vec![format!("+refs/heads/*:{}", kept_branch(id, "*"))];
        if let Some(branch) = as_itself {
            let full = Ref::Local(branch.to_owned()).full();
            refspecs.push(format!("+{full}:{full}"));
        }
        if holding {
            refspecs.push(format!("+HEAD:{}", held_head(id)));
        }
        self.fetch_from(pipe, &refspecs)
    }

    /// Fetches what `refspecs` name from a repository that serves the fetch at the other end of
    /// `pipe`, run with `args`.
    fn fetch_through(&self, pipe: &Path, args: &[&OsStr], refspecs: &[String]) -> Result<()> {
        self.fetching()?.arg(ext_address(pipe, args)).args(refspecs).run()
    }

    /// A fetch, all at once, from a repository that serves it at the other end of a pipe, which
    /// starts with `GIT_PROTOCOL` set to what it is to hand the other end: this machine's program,
    /// in this machine's repository; the pipe's address and the refspecs to follow.
    fn fetching(&self) -> Result<Git> {
        Ok(Hookless::read(&Place::Here, &self.path)?
            .git(&self.path)?
            .env(PROTOCOL.0, PROTOCOL.1)
            .args([
                "-c",
                "protocol.ext.allow=always",
                "fetch",
                "--quiet",
                "--atomic",
            ])
            .args(["--no-tags", "--no-write-fetch-head", "--no-auto-gc"]))
    }
}

/// Git's `ext::` address for the connection `program` makes when run with `args`: each word with
/// its spaces and percent signs escaped, as `git remote-ext` reads them.
fn ext_address(program: &Path, args: &[&OsStr]) -> OsString {
    let mut address = b"ext::".to_vec();
    let words = std::iter::once(program.as_os_str()).chain(args.iter().copied());
    for (n, word) in words.enumerate() {
        if n > 0 {
            address.push(b' ');
        }
        for &byte in word.as_bytes() {
            if matches!(byte, b' ' | b'%') {
                address.push(b'%');
            }
            address.push(byte);
        }
    }
    OsString::from_vec(address)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pipes_words_keep_their_spaces_and_percent_signs() {
        let address = ext_address(
            Path::new("/Applications/My Koyo.app/koyo"),
            &[OsStr::new("pipe"), OsStr::new("100%")],
        );
        assert_eq!(address, "ext::/Applications/My% Koyo.app/koyo pipe 100%%");
    }
}
