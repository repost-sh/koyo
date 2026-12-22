//! What a terminal is called wherever it's shown: the title its program set, else what it runs,
//! the same on every client.

/// What a terminal is called wherever it's shown, of the title its program set, what it runs and
/// whether it runs a chat (`TerminalRecord::title`, `runs`, `chat`): the title, else what it
/// runs. A chat's CLI leads the title it sets with a mark of what it's doing, as Claude Code leads
/// its with `✳` and, at work, with a spinner, which a chat's title leaves out, so the spinner
/// turning changes nothing shown.
pub fn display_title<'a>(title: Option<&'a str>, runs: &'a str, chat: bool) -> &'a str {
    match title {
        Some(title) if chat => unmarked(title),
        Some(title) => title,
        None => runs,
    }
}

/// `title` without the mark its CLI leads it with, a sign that's no letter or digit and a space
/// before a name; a title without one as it is.
fn unmarked(title: &str) -> &str {
    let mut rest = title.chars();
    let marked = rest.next().is_some_and(|mark| !mark.is_alphanumeric());
    let named = rest.as_str().strip_prefix(' ').map(str::trim_start);
    named.filter(|name| marked && !name.is_empty()).unwrap_or(title)
}

/// The title a program set by saying `said`: an empty one is none.
pub fn titled(said: String) -> Option<String> {
    (!said.is_empty()).then_some(said)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A chat's title leaves out the mark its CLI leads it with, so its spinner turning says the
    /// same title each time; any other terminal's title is its program's whole.
    #[test]
    fn a_chats_title_leaves_out_the_mark_its_cli_leads_it_with() {
        let chat = |title| display_title(Some(title), "claude", true);
        assert_eq!(chat("✳ Claude Code"), "Claude Code");
        assert_eq!(chat("⠂ Fix the build"), chat("⠐ Fix the build"), "a spinner's ticks");
        assert_eq!(chat("⠐ Fix the build"), "Fix the build");
        assert_eq!(chat("Fix the build"), "Fix the build");
        assert_eq!(chat("~/work — agy"), "~/work — agy");
        assert_eq!(chat("✳ "), "✳ ");
        assert_eq!(display_title(Some("✳ notes"), "zsh", false), "✳ notes", "not a chat's");
        assert_eq!(display_title(None, "claude", true), "claude");
    }
}
