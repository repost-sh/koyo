//! Where the launcher opened: the checkout a tab would open on, the tabs open on it, which a row
//! switches to rather than opening again, and its chats no tab shows, which a row brings back;
//! or, for an unpinned page, no project's place. Taken as it opens, as nothing changes behind it
//! while it's up.

use std::sync::Arc;

use gpui_kit::{App, Image, SharedString};
use koyo_agent::ids::ThreadId;

use super::Opens;
use crate::history::{self, Place};
use crate::model::{Front, Pane, PaneKind, TermRef};
use crate::place::HostId;
use crate::shell::Shell;

pub struct Here {
    pub place: Place,
    /// The host of the checkout it opens on, whose chats it lists and opens; this machine where
    /// only a page opens.
    pub host: HostId,
    /// The checkout's panes, but those of the tab shown, which there's no switching to.
    pub tabs: Vec<OpenTab>,
    /// The checkout's chats no tab shows, the latest first.
    pub chats: Vec<(ThreadId, SharedString)>,
    /// What opens here: any kind of tab on the branch the person is in, or only an unpinned page
    /// (`docs/layout.md`).
    pub opens: Opens,
}

pub struct OpenTab {
    pub pane: u64,
    pub kind: PaneKind,
    pub title: SharedString,
    /// A browser pane's address; empty for the rest.
    pub url: String,
    /// A device pane's device, by its id.
    pub device: Option<String>,
    pub favicon: Option<Arc<Image>>,
    /// The terminal it stands for, when it's one of a terminal group's, each listed as a tab.
    pub terminal: Option<TermRef>,
}

/// What `pane` lists as among the open tabs, those of the tab `shown` aside: itself, or each
/// terminal of its terminal group but the one shown there; nothing for a page's `DevTools`.
fn open_tabs(pane: &Pane, shown: &[u64], cx: &App) -> Vec<OpenTab> {
    let showing = shown.contains(&pane.id);
    if let Some(group) = pane.terminal_group() {
        return (group.terminals().iter())
            .filter(|grouped| !(showing && grouped.terminal == group.shown().terminal))
            .map(|grouped| OpenTab {
                pane: pane.id,
                kind: PaneKind::Terminal,
                title: grouped.title.clone(),
                url: String::new(),
                device: None,
                favicon: None,
                terminal: Some(grouped.terminal.clone()),
            })
            .collect();
    }
    if showing || pane.is_inspector() {
        return Vec::new();
    }
    let device = (pane.device_view()).and_then(|view| Some(view.read(cx).chosen()?.udid.clone()));
    vec![OpenTab {
        pane: pane.id,
        kind: pane.kind(),
        title: pane.title.clone(),
        url: pane.address().unwrap_or_default().to_owned(),
        device,
        favicon: pane.favicon_on(crate::providers::dark(cx)),
        terminal: None,
    }]
}

impl Here {
    /// Where `shell` opens what's `asked` for now. A tab opens on the branch the person is in.
    /// Asked for an unpinned page, or in no branch, as with a pinned or an unpinned page shown or
    /// no branch selected, as in a space with no project, only a page opens, unpinned in the
    /// space shown, and the place is no project's; a pinned or an unpinned page's address is
    /// changed there too.
    pub fn of(shell: &Shell, asked: Opens, cx: &App) -> Here {
        let workspace = &shell.shared.read(cx).workspace;
        let in_branch = (workspace
            .project(shell.win)
            .zip(workspace.branch(shell.win)))
        .filter(|_| !asked.unpinned() && !shell.shared.read(cx).opens_loose(shell.win));
        let Some((project, unit)) = in_branch else {
            return Here::unpinned();
        };
        let place = Place {
            worktree: Some(unit.id.clone()),
            project: Some(project.key.clone()),
        };
        let shown: Vec<u64> = match workspace.front(shell.win) {
            Some(Front::Checkout(at)) => workspace.tab(at),
            _ => None,
        }
        .map(|tab| tab.panes().iter().map(|pane| pane.id).collect())
        .unwrap_or_default();
        let tabs = (unit.tabs().iter())
            .flat_map(|tab| tab.panes())
            .flat_map(|pane| open_tabs(pane, &shown, cx))
            .collect();
        let chats = (shell.shared.read(cx)).chats_without_tabs(&unit.seat(), cx);
        Here {
            place,
            host: unit.host,
            tabs,
            chats,
            opens: Opens::Tab,
        }
    }

    /// Whether any kind of tab opens here, to choose among, and not only an unpinned page.
    pub fn offers_kinds(&self) -> bool {
        !self.opens.unpinned()
    }

    /// Where an unpinned page opens: no project's place, with no branch's tab or chat to go to.
    fn unpinned() -> Here {
        let place = Place {
            worktree: None,
            project: None,
        };
        Here {
            place,
            host: HostId::This,
            tabs: Vec::new(),
            chats: Vec::new(),
            opens: Opens::UnpinnedPage,
        }
    }

    /// The open tabs of `kind`.
    pub fn tabs_of(&self, kind: PaneKind) -> impl Iterator<Item = &OpenTab> {
        self.tabs.iter().filter(move |tab| tab.kind == kind)
    }

    /// The browser tab showing the page at `url`, as Firefox matches them: whatever its scheme,
    /// `www.` or trailing slash.
    pub fn tab_showing(&self, url: &str) -> Option<&OpenTab> {
        let key = history::same_page_key(url);
        self.tabs_of(PaneKind::Browser)
            .find(|tab| history::same_page_key(&tab.url) == key)
    }
}
