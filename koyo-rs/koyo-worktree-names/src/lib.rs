//! What a new worktree's folder and branch are named: after what the person called it, or for an
//! existing branch the branch itself, made a slug git takes in a branch name and a folder's
//! ([`slugify`]), a new branch under the person's prefix ([`prefixed`]). The host that makes the
//! worktree names them so (`koyo-git`), and New Worktree, the Mac's and the phone's, says so
//! before it's made. Nothing here reads a repository: a new branch whose name is taken there may
//! yet get a number.

/// What starts a new worktree, as its names need it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Start<'a> {
    /// A new branch, put under `prefix/` when there's one.
    NewBranch { prefix: Option<&'a str> },
    /// The branch `branch`, by its name without its remote's, which exists already.
    Existing { branch: &'a str },
}

/// What the folder, and a new branch, are named after: the slug of `name`, or for an existing
/// branch when `name` is empty, of the last part of the branch's name. Empty if neither has one.
pub fn slug(name: &str, start: Start<'_>) -> String {
    match (start, name.trim()) {
        (Start::Existing { branch }, "") => slugify(branch.rsplit('/').next().unwrap_or("")),
        (_, name) => slugify(name),
    }
}

/// The branch a worktree called `name` checks out: a new one named after it under its prefix,
/// which may yet get a number if that name is taken; an existing one its own name.
pub fn branch(name: &str, start: Start<'_>) -> String {
    match start {
        Start::NewBranch { prefix } => prefixed(prefix, &slug(name, start)),
        Start::Existing { branch } => branch.to_owned(),
    }
}

/// Turns what the person typed into a folder and branch name: lowercase, with every run of
/// characters other than letters, digits, `.`, `_` and `-` made one `-`, and nothing git refuses
/// in a branch name (`..`, leading or trailing `.` and `-`, a `.lock` ending).
pub fn slugify(name: &str) -> String {
    let mut slug = String::new();
    for c in name.to_lowercase().chars() {
        let c = if c.is_alphanumeric() || matches!(c, '.' | '_' | '-') {
            c
        } else {
            '-'
        };
        let repeated = matches!(c, '-' | '.') && slug.ends_with(c);
        if !repeated {
            slug.push(c);
        }
    }
    let mut slug = slug.trim_matches(['-', '.']);
    while let Some(stem) = slug.strip_suffix(".lock") {
        slug = stem.trim_end_matches(['-', '.']);
    }
    slug.to_owned()
}

/// `name` under `prefix/`, when there's a prefix.
pub fn prefixed(prefix: Option<&str>, name: &str) -> String {
    match prefix {
        Some(prefix) => format!("{prefix}/{name}"),
        None => name.to_owned(),
    }
}

#[cfg(test)]
mod tests;
