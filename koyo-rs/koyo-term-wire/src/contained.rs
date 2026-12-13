//! What bounds the work a held seat, a chat in a worktree's container, keeps in the server's
//! terminal daemon: its state lives outside the container's limits, so the daemon counts it, and
//! the app, which opens terminals for a seat, reads the same count from the records it follows.

/// The most terminals a held worktree keeps, until each is closed, whichever way it opened them:
/// through its terminal tools on the daemon's `contained.sock`, and as tabs, or chats' CLIs, the
/// app opens for it (`OpenRequest::held`). One count, the daemon's, of the records it keeps
/// ([`crate::TerminalRecord::held_in`]).
pub const HELD_TERMINALS: usize = 16;

/// What a held worktree at its [`HELD_TERMINALS`] is told when it asks for another.
pub fn held_terminals_full() -> String {
    format!(
        "A chat on a server keeps at most {HELD_TERMINALS} terminals open in its worktree; close one first."
    )
}
