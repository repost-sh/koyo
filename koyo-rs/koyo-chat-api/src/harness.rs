//! The harnesses Koyo runs, the agents' command lines (`docs/hosts.md` 5.2): each by the word the
//! agent host names its provider by, and by what Koyo calls it wherever it names it, the Mac and
//! the phone alike. Where each is found on a machine, and how it's kept and run there, is the
//! machine's (`koyo_daemon::harnesses`).

use std::fmt;
use std::str::FromStr;

/// A harness Koyo runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Harness {
    Claude,
    Antigravity,
    Gemini,
    Grok,
    Opencode,
}

impl Harness {
    pub const ALL: [Harness; 5] = [
        Harness::Claude,
        Harness::Antigravity,
        Harness::Gemini,
        Harness::Grok,
        Harness::Opencode,
    ];

    /// Its word, which the agent host names its provider by and a record its name ends with.
    pub const fn word(self) -> &'static str {
        match self {
            Harness::Claude => "claude",
            Harness::Antigravity => "antigravity",
            Harness::Gemini => "gemini",
            Harness::Grok => "grok",
            Harness::Opencode => "opencode",
        }
    }

    /// What it's called wherever Koyo names it.
    pub const fn name(self) -> &'static str {
        match self {
            Harness::Claude => "Claude Code",
            Harness::Antigravity => "Google Antigravity",
            Harness::Gemini => "Gemini CLI",
            Harness::Grok => "SpaceXSI",
            Harness::Opencode => "OpenCode",
        }
    }
}

impl fmt::Display for Harness {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

impl FromStr for Harness {
    type Err = String;

    /// The harness of `word`, as [`Harness::word`] says it.
    fn from_str(word: &str) -> Result<Harness, String> {
        (Harness::ALL.into_iter())
            .find(|harness| harness.word() == word)
            .ok_or_else(|| format!("{word} isn't a harness Koyo runs"))
    }
}
