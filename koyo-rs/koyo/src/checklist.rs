//! What a checklist says (`docs/cloud.md` 6.3, 6.6): a line for each thing under way, done or
//! failed, marked as it stands, each step of one on a line of its own under it, with how it goes
//! said beside it, quieter; and lines said as they are, with no mark, as why it failed. Nothing here draws: `shell::checklist` does.

/// A line of a checklist.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub words: String,
    /// What's said beside its words, quieter: how a step under way goes, "1m 42s · about 4 min
    /// left".
    pub aside: Option<String>,
    /// How what it says stands; none for a line said as it is, as why something failed.
    pub mark: Option<Mark>,
    /// Whether it's a step of the marked line above it, drawn under that line's words.
    pub step: bool,
}

/// How what a line says stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    /// Under way: a spinner turns beside it.
    Working,
    /// Done: a check.
    Done,
    /// Failed: an X.
    Failed,
}

impl Line {
    /// `words`, marked as `mark` says.
    pub fn marked(mark: Mark, words: impl Into<String>) -> Line {
        Line {
            words: words.into(),
            aside: None,
            mark: Some(mark),
            step: false,
        }
    }

    /// `words`, said as they are.
    pub fn said(words: impl Into<String>) -> Line {
        Line {
            words: words.into(),
            aside: None,
            mark: None,
            step: false,
        }
    }
}

impl Line {
    /// The line with `aside` said beside its words, when there's one.
    pub fn beside(self, aside: Option<String>) -> Line {
        Line { aside, ..self }
    }
}

/// What's under way, done or failed, as `mark` says, in `words`; under it its steps, those it
/// took, `done`, checked, then the one it's at, `at`, marked as it is.
pub fn task(
    words: String,
    mark: Mark,
    done: impl IntoIterator<Item = String>,
    at: Option<String>,
) -> Vec<Line> {
    let step = |mark, words| Line {
        step: true,
        ..Line::marked(mark, words)
    };
    std::iter::once(Line::marked(mark, words))
        .chain(done.into_iter().map(|words| step(Mark::Done, words)))
        .chain(at.map(|words| step(mark, words)))
        .collect()
}
