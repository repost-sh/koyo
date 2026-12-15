//! The Editor's server, code-server, as every program that runs one has it: the app, for this
//! Mac's worktrees, and the workspace service, for a worktree on a server or in its container.
//! What the link between Koyo and the workbench's companion extension says (`wire`); the server's
//! settings and its command line, wherever it listens (`config`); where an install's server is
//! (`tree`); and ending a server that a program which died left running (`left_over`).

mod config;
mod left_over;
mod tree;
pub mod wire;

pub use config::{COOKIE, Listen, argv, config, node_in, settings};
pub use left_over::end_left_over;
pub use tree::tree;
