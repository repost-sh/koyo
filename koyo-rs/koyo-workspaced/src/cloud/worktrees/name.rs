//! A worktree's container's name, which its checkout's folder in the work folder has too
//! (`docs/cloud.md` C11, 3.2): from `<project>-<worktree>`, lower-case letters, digits and `-`,
//! starting with a letter, at most 50 characters and not ending in `-`, made unique on the server
//! with `-2`, `-3`.

/// The longest name.
const LONGEST: usize = 50;
/// How many numbered names are tried before the name is given up on.
const TRIES: usize = 1000;

/// The name of a container for the worktree `worktree` of the project `project`: the first that
/// isn't `taken`; none when every one is.
pub fn name(project: &str, worktree: &str, taken: &dyn Fn(&str) -> bool) -> Option<String> {
    let stem = stem(&format!("{project}-{worktree}"));
    (1..=TRIES).find_map(|n| {
        let suffix = if n == 1 { String::new() } else { format!("-{n}") };
        let kept = LONGEST - suffix.len();
        let cut = stem[..stem.len().min(kept)].trim_end_matches('-');
        let name = format!("{cut}{suffix}");
        (!taken(&name)).then_some(name)
    })
}

/// `words` in lower-case ASCII letters, digits and single `-`s, starting with a letter: `koyo`
/// when nothing of it is left.
pub fn stem(words: &str) -> String {
    let mut stem = String::new();
    for c in words.chars().flat_map(char::to_lowercase) {
        if c.is_ascii_lowercase() || (c.is_ascii_digit() && !stem.is_empty()) {
            stem.push(c);
        } else if !stem.is_empty() && !stem.ends_with('-') {
            stem.push('-');
        }
    }
    let stem = stem.trim_end_matches('-');
    if stem.is_empty() {
        "koyo".to_owned()
    } else {
        stem.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn free(_: &str) -> bool {
        false
    }

    #[test]
    fn a_name_is_the_project_and_the_worktree_in_lower_case_letters_digits_and_dashes() {
        assert_eq!(name("monorepo", "fix-login", &free).as_deref(), Some("monorepo-fix-login"));
        assert_eq!(name("My App", "Fix Login!", &free).as_deref(), Some("my-app-fix-login"));
        assert_eq!(name("3d-tools", "v1.2_rc", &free).as_deref(), Some("d-tools-v1-2-rc"));
        assert_eq!(name("ünï", "ça", &free).as_deref(), Some("n-a"));
        assert_eq!(name("42", "!!", &free).as_deref(), Some("koyo"));
    }

    #[test]
    fn a_long_name_is_cut_to_fifty_never_ending_in_a_dash() {
        let long = name("a-very-long-project-name-indeed", "and-a-long-worktree-name-too", &free);
        let long = long.unwrap();
        assert_eq!(long, "a-very-long-project-name-indeed-and-a-long-worktre");
        assert_eq!(long.len(), 50);
        let dashed = name("abcdefghijklmnopqrstuvwxyzabcdefghijklmnopqrstuvw", "x", &free);
        assert_eq!(dashed.as_deref(), Some("abcdefghijklmnopqrstuvwxyzabcdefghijklmnopqrstuvw"));
    }

    #[test]
    fn a_taken_name_gets_the_next_number_within_fifty() {
        let taken = |name: &str| ["app-fix", "app-fix-2"].contains(&name);
        assert_eq!(name("app", "fix", &taken).as_deref(), Some("app-fix-3"));
        let long = "abcdefghijklmnopqrstuvwxyzabcdefghijklmnopqrstuvwx";
        let first = name(long, "y", &free).unwrap();
        let second = name(long, "y", &|name: &str| name == first).unwrap();
        assert_eq!(second, "abcdefghijklmnopqrstuvwxyzabcdefghijklmnopqrstuv-2");
        assert_eq!(name("app", "fix", &|_| true), None);
    }
}
