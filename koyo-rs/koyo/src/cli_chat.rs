//! A chat that runs in a provider's own CLI, drawn by one of Koyo's terminals (`docs/chat.md`):
//! who it is, and the one request that opens its terminal, which names the chat and leaves its
//! command to the host (`CliChat::command`, `docs/remote.md` 6.5). What the terminal runs there,
//! `koyo cli-chat`, is the host's (`koyo_host::cli_chat`): nothing here knows a CLI's flags or
//! what a CLI reports.

use std::path::Path;

use koyo_agent::ids::CliChatId;
pub use koyo_term_control::CliChat;
use koyo_term_control::{OpenRequest, Place, Program, Selector};

/// A new chat in `provider`'s CLI.
pub fn mint(provider: &str) -> CliChat {
    CliChat {
        provider: provider.to_owned(),
        id: CliChatId::fresh().0,
    }
}

/// What opens `chat`'s terminal in the checkout at `worktree`, the first time and every time
/// after: the chat, which the host's daemon runs with its own `koyo` on its own data folder
/// (`CliChat::command`), and finds the terminal of by it, which it starts again when its process
/// ended.
pub fn request(chat: &CliChat, worktree: &Path) -> OpenRequest {
    OpenRequest::new(
        Place::worktree(Selector::Path(worktree.to_path_buf())),
        Program::Chat(chat.clone()),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_chats_terminal_runs_the_chat() {
        let chat = mint("claude");
        let request = request(&chat, Path::new("/work"));
        assert_eq!(request.program, Some(Program::Chat(chat)));
    }
}
