//! A place in a file to show in the Editor: what a link in a chat or a terminal, Go to File
//! and an agent's `file_open` each turn what they were given into.

use std::path::PathBuf;

/// A file, relative to its checkout or absolute, and where in it the cursor goes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    pub path: PathBuf,
    pub at: Option<At>,
}

/// Where in a file: a line and a column, each counted from 1 as links and compilers print
/// them; no column is the line's start.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct At {
    pub line: u32,
    pub column: Option<u32>,
}

impl At {
    /// The start of line `line`.
    pub fn line(line: u32) -> At {
        At { line, column: None }
    }
}

impl Place {
    /// The file at `path`, the cursor where it was or at its start.
    pub fn file(path: impl Into<PathBuf>) -> Place {
        Place {
            path: path.into(),
            at: None,
        }
    }
}
