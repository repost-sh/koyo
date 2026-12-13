//! Acts: every change an executor makes to the window, each on a target a resolver gave it and
//! found again before it changes anything.

mod projects;
mod tabs;

pub(crate) use projects::{Branching, Inspecting};
pub(crate) use tabs::Closing;
