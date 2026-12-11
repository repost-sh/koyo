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
    /// environment and its own guesses count as they do for a commit. Refused in git's words
    /// when it can't say who, as a commit there would be.
    pub fn of(place: &Place, dir: &Path) -> Result<Signature> {
        let said = |var: &str| ident(&Git::at(place, dir).args(["var", var]).read()?);
        Ok(Signature {
            author: said("GIT_AUTHOR_IDENT")?,
            committer: said("GIT_COMMITTER_IDENT")?,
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
