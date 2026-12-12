//! How a step of a making or a save goes as it's under way (`docs/cloud.md` 6.1, 6.3): when it
//! began, by this server's clock, what the tool at work counted of it (`nix`, `compose`), and how
//! long it and the steps after it take, as the project's last times say (`store::timings`).

use std::path::Path;

use koyo_workspace_control::{Count, Pace};

use crate::store::{Store, Timed};

/// A step `step` of the project at `project` begun at `since`, its count `count`, the steps
/// `after` it to be taken after it, once they're known, as the times `store` keeps say they
/// take.
pub fn pace(
    store: &Store,
    project: &Path,
    (step, after): (Timed, Option<&[Timed]>),
    since: u64,
    count: Option<Count>,
) -> Pace {
    let takes = |step: &Timed| store.takes(project, *step);
    Pace {
        since,
        count,
        takes: takes(&step),
        after: after.and_then(|after| after.iter().map(takes).sum()),
    }
}

/// What a tool counts, passed on each time it changes: Nix's paths, a few a second at most, and
/// never what it says of each one's bytes; or the bytes Compose's pulls fetch, as often as Docker
/// says them; the followers of a making or a save are sent each burst of changes once it settles,
/// or half a second into one that goes on (`follow`).
pub struct Counting<'a> {
    heard: &'a dyn Fn(Option<Count>),
    told: Option<Count>,
}

impl<'a> Counting<'a> {
    /// Passing on to `heard`.
    pub fn to(heard: &'a dyn Fn(Option<Count>)) -> Self {
        Counting { heard, told: None }
    }

    /// The tool counted `count`.
    pub fn counted(&mut self, count: Count) {
        if self.told != Some(count) {
            (self.heard)(Some(count));
            self.told = Some(count);
        }
    }

    /// The tool is done counting: nothing's counted any more.
    pub fn done(self) {
        if self.told.is_some() {
            (self.heard)(None);
        }
    }
}
