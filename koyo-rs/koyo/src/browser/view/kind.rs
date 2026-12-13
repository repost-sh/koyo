//! What a pane's browser shows: a page the person browses, another page's `DevTools`, or the
//! Editor's workbench.

use gpui_kit::{Entity, Subscription};
use koyo_browser_ipc as ipc;

use super::BrowserView;
use crate::browser::profiles::By;
use crate::place::Key;

pub(in crate::browser) enum Kind {
    /// A page of `project`'s, opened by `by` in `profile`, the one its pages used then
    /// (`browser::profile`).
    Page {
        profile: String,
        project: Option<Key>,
        by: By,
    },
    /// The `DevTools` of another pane's page. They open once the page is open, and the
    /// host closes them with it.
    DevTools {
        inspected: Entity<BrowserView>,
        /// A point of the page to reveal when the inspector opens.
        inspect: Option<ipc::Point>,
        _inspected: Subscription,
    },
    /// The Editor's workbench (`crate::editor`): a page of Koyo's own, not one the person
    /// browses, in the profile kept for it (`profiles::EDITOR`), with none of a page's
    /// controls. Its server lets in only who holds its cookie, which the profile is given
    /// before the workbench loads (`workbench.rs`).
    Editor(Workbench),
}

/// Where the Editor's workbench is, and what its server knows the app by.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Workbench {
    /// The workbench's address, on its worktree's folder.
    pub url: String,
    /// The server's address, which the cookie is for.
    pub server: String,
    pub cookie: Cookie,
}

/// A cookie a page's server knows the app by.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cookie {
    pub name: &'static str,
    pub value: String,
}
