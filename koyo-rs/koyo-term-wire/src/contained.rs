//! What bounds the work a held seat, a chat in a worktree's container, keeps in the server's
//! terminal daemon: its state lives outside the container's limits, so the daemon and the app
//! each count it.

/// The most live terminals a held worktree keeps open by each way it opens them: through its
/// terminal tools on the daemon's `contained.sock`, and as tabs the app opens for it.
pub const HELD_TERMINALS: usize = 16;
