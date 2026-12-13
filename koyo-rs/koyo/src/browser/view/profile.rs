//! Who opened a page, which the profile it's of goes by (`browser/profiles.rs`), and whether
//! it's open in a profile its pages no longer use, so it closes and opens again in the right
//! one (`Browsers::profiles_changed`).

use gpui_kit::{App, Context, Window};

use super::{BrowserView, Kind};
use crate::browser::profiles::By;
use crate::place::Key;

impl BrowserView {
    /// A page of `project`'s profile, or of none's, at `url` (empty for the start page).
    pub fn new(
        url: String,
        project: Option<&Key>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let kind = Kind::Page {
            profile: crate::browser::profile(project, By::Person, cx).to_owned(),
            project: project.cloned(),
            by: By::Person,
        };
        Self::with_kind(None, url, kind, window, cx)
    }

    /// Who opened the page, the person unless it's an agent's (`made_by`).
    pub fn by(&self) -> By {
        match self.kind {
            Kind::Page { by, .. } => by,
            Kind::DevTools { .. } | Kind::Editor { .. } => By::Person,
        }
    }

    /// The page is `made`'s, as one an agent's tool opened, or such a page opened, is: it opens
    /// in the profile that says (`browser/profiles.rs`).
    pub fn made_by(&mut self, made: By) {
        if let Kind::Page { by, .. } = &mut self.kind {
            *by = made;
        }
    }

    /// Whether the page is open, in the host of `epoch`, in a profile its pages no longer use:
    /// its project was put on another, the profile deleted, or agents' pages kept apart or no
    /// longer. One not open opens in the right one; `DevTools` are their page's.
    pub(in crate::browser) fn profile_moved(&self, epoch: u64, cx: &App) -> bool {
        let Kind::Page {
            profile,
            project,
            by,
        } = &self.kind
        else {
            return false;
        };
        self.opened == Some(epoch) && *profile != crate::browser::profile(project.as_ref(), *by, cx)
    }
}
