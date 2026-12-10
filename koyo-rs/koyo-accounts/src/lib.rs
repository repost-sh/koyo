//! Claude Code accounts with no UI: the pool's accounts, each a token `claude setup-token` made,
//! the account in use, and each account's usage as chats' replies report it, with its pace and
//! its reset times drawn (`pool`, `pace`, `oauth`); and Claude Code's global config a key at a
//! time, which the gateway keeps the same on every device (`claude_config`). Parts are ported
//! from claude-swap (`cswap`) at commit 0fe22a8, each such module opening with the cswap module
//! it ports. The app wires the accounts in `koyo/src/accounts/`; the gateway gives the account
//! in use to what each device starts, and records the usage its device's chats hear.
//!
//! Where Claude Code's files are comes through an [`Env`]: the home folder and Claude Code's
//! variables. Tests run on a sandbox (`testing::Sandbox`), whose writes the guard holds inside
//! its folder and off the real login.

pub mod claude_config;
pub(crate) mod claude_locks;
pub mod env;
pub mod error;
pub mod fsutil;
pub(crate) mod guard;
pub mod oauth;
pub mod pace;
pub mod paths;
pub mod pool;
mod random;
#[cfg(test)]
mod testing;

pub use env::{Env, Vars};
pub use error::{AccountsError, Result};
