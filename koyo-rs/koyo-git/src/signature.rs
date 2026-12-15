//! Who a commit is by: its author and its committer, as git would write them on a commit made in
//! a checkout now (`git var`), and given so to a commit made somewhere else.

use std::path::Path;

use koyo_place::Place;

use crate::command::{Git, GitError, Result};

/// Who a commit is by: its author's name and address, and its committer's.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Signature {
    pub author: (String, String),
    pub committer: (String, String),
}

impl Signature {
    /// Who git would write on a commit made in the checkout `dir`, in `place`, now, as `git var`
    /// says it: the repository's config, the person's own and what either includes, git's
    /// environment and its own guesses count as they do for a commit. Refused in the line git
    /// ends on when it can't say who, as a commit there would be, none of its advice before it.
    pub fn of(place: &Place, dir: &Path) -> Result<Signature> {
        Ok(Signature {
            author: author(place, dir)?,
            committer: said(place, dir, "GIT_COMMITTER_IDENT")?,
        })
    }

    /// `git`, committing by this signature whoever its repository says commits.
    pub(crate) fn on(&self, git: Git) -> Git {
        git.env("GIT_AUTHOR_NAME", &self.author.0)
            .env("GIT_AUTHOR_EMAIL", &self.author.1)
            .env("GIT_COMMITTER_NAME", &self.committer.0)
            .env("GIT_COMMITTER_EMAIL", &self.committer.1)
    }
}

/// Who git would write as the author of a commit made in the checkout `dir`, in `place`, now, as
/// [`Signature::of`] says it: refused in the line git ends on when git can't say who.
pub(crate) fn author(place: &Place, dir: &Path) -> Result<(String, String)> {
    said(place, dir, "GIT_AUTHOR_IDENT")
}

/// Who `git var` says `var`, an ident, is in the checkout `dir`, in `place`: refused in the line
/// git ends on, where it says what stopped it after its advice on telling it who commits.
fn said(place: &Place, dir: &Path, var: &str) -> Result<(String, String)> {
    let said = Git::at(place, dir)?.args(["var", var]).read().map_err(|refused| ended(&refused))?;
    ident(&said)
}

/// `refused`, git's refusal to say who commits, as the line it ends on.
fn ended(refused: &GitError) -> GitError {
    let words = &refused.message;
    let line = words.rsplit_once('\n').map_or(words.as_str(), |(_, line)| line);
    GitError {
        message: line.trim().to_owned(),
    }
}

/// The name and address of `line`, who commits as git writes it, `Ana Lima <ana@example.com>
/// 1797008772 +0100`, where neither has a `<` or a `>`.
fn ident(line: &str) -> Result<(String, String)> {
    let parts = (line.split_once(" <"))
        .and_then(|(name, rest)| Some((name, rest.split_once('>')?.0)));
    let (name, email) = parts.ok_or_else(|| {
        GitError::refused(format!("Git said {} of who commits.", line.trim()))
    })?;
    Ok((name.to_owned(), email.to_owned()))
}
