//! A chat that runs in a provider's own CLI, drawn by one of Koyo's terminals (`docs/chat.md`):
//! who it is, and the one request that opens its terminal, which names the chat and leaves its
//! command to the host (`CliChat::command`, `docs/remote.md` 6.5). What the terminal runs there,
//! `koyo cli-chat`, is the host's (`koyo_host::cli_chat`): nothing here knows a CLI's flags or
//! what a CLI reports.

use std::path::Path;

use koyo_agent::protocol::ids::CliChatId;
pub use koyo_term_control::CliChat;
use koyo_term_control::{Naming, OpenRequest, Place, Program, Selector};

/// A new chat in `provider`'s CLI.
pub fn mint(provider: &str) -> CliChat {
    CliChat {
        provider: provider.to_owned(),
        id: CliChatId::fresh().0,
    }
}

/// What opens `chat`'s terminal in the checkout at `worktree`, the first time and every time
/// after: the chat, which the host's daemon runs with its own `koyo` on its own data folder
/// (`CliChat::command`). The terminal starts its process again when it's opened after its
/// process ended.
pub fn request(chat: &CliChat, worktree: &Path) -> OpenRequest {
    OpenRequest {
        respawn: true,
        ..OpenRequest::new(
            Place::worktree(Selector::Path(worktree.to_path_buf())),
            Naming::Exactly(terminal_name(chat)),
            Program::Chat(chat.clone()),
        )
    }
}

/// What `chat`'s terminal is called in its worktree: the 32 digits of its id, which is a name
/// the daemon takes and no other chat's, so a chat never attaches to another's terminal.
pub fn terminal_name(chat: &CliChat) -> String {
    chat.id.chars().filter(|c| *c != '-').collect()
}

/// The title of a chat whose CLI leads the title it gives its terminal with a mark of what
/// it's doing (`CliStatus::marks_title`), as Claude Code leads its with `✳` and, at work, with
/// a spinner: the terminal's title without the mark. Koyo marks a chat's tab itself, from what
/// the CLI reports.
pub fn unmarked(of_terminal: &str) -> &str {
    let mut rest = of_terminal.chars();
    let marked = rest.next().is_some_and(|mark| !mark.is_alphanumeric());
    let named = rest.as_str().strip_prefix(' ').map(str::trim_start);
    named.filter(|name| marked && !name.is_empty()).unwrap_or(of_terminal)
}

#[cfg(test)]
mod tests {
    use koyo_term_control::terminal::is_terminal_name;

    use super::*;

    #[test]
    fn a_marked_title_is_its_terminals_without_the_mark_its_cli_leads_it_with() {
        assert_eq!(unmarked("✳ Claude Code"), "Claude Code");
        assert_eq!(unmarked("◐ Fix the build"), "Fix the build");
        assert_eq!(unmarked("Fix the build"), "Fix the build");
        assert_eq!(unmarked("~/work — agy"), "~/work — agy");
        assert_eq!(unmarked("✳ "), "✳ ");
    }

    #[test]
    fn a_chats_terminal_runs_the_chat_and_opens_again_after_its_process_ended() {
        let chat = mint("claude");
        let request = request(&chat, Path::new("/work"));
        assert_eq!(request.program, Some(Program::Chat(chat)));
        assert!(request.respawn);
    }

    #[test]
    fn a_chats_terminal_has_a_name_the_daemon_takes_and_no_other_chats() {
        let (a, b) = (mint("claude"), mint("claude"));
        for chat in [&a, &b] {
            let name = terminal_name(chat);
            assert!(is_terminal_name(&name), "{name}");
            assert_eq!(name.len(), 32);
        }
        assert_ne!(terminal_name(&a), terminal_name(&b));
    }
}
