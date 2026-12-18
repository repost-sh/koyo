//! The new-tab launcher: ⌘T, or a tab strip's +, opens a New Tab pane on the branch the person
//! is in, and a branch with no tab shows one; what's picked in it takes its place. Wherever the
//! person is in no branch it floats over the window instead. Under its field, a tile for each
//! kind of tab it opens, a browser tab, a chat, a terminal, the worktree's Editor, the agent
//! desktop, a device, or a new worktree, is lit for the one Enter opens; Tab and ⇧Tab go through them, and a click opens one.
//! What's typed is an address or a search, a message for a new chat, which opens where the field
//! says and ← and → change (`chat_in`), or a command for a new terminal; with nothing typed,
//! Enter opens an empty tab of the kind. Under the tiles, what the history holds for it,
//! filtered as it's typed, and the tabs open already.
//!
//! ⌘L opens it on the page the person is in, as Arc's does: the page's address in the field, all
//! of it selected, and what's typed over it loads in that page rather than a new tab. It needs
//! a page: with none in the tab shown it opens nothing.
//!
//! The + after the unpinned pages opens it for an unpinned page only (`docs/layout.md`), as ⌘T
//! does wherever the person is in no branch: the field alone, no kind to pick (`Opens`).

mod act;
mod chat_in;
mod dismissed;
mod here;
mod pane;
mod render;
mod rows;
mod suggest;
#[cfg(test)]
mod tests;
mod view;
#[cfg(feature = "visual-check")]
pub mod visual;

use std::sync::Arc;

use gpui_kit::assets::IconName;
use gpui_kit::{
    App, Context, Div, Entity, Image, InteractiveElement as _, KeyBinding, Window, actions,
};

pub use self::pane::Panes;
#[cfg(test)]
pub use self::view::Launcher;
use crate::browser::BrowserView;
use crate::model::{Front, NewPane, PaneKind, Win};
use crate::shell::{Shared, Shell};

actions!(
    launcher,
    [
        /// Opens the launcher over the window, or closes it when it's open.
        NewTab,
        /// Opens the launcher over the window for an unpinned page of the space shown, wherever
        /// the person is: the + after the unpinned pages.
        NewUnpinnedPage,
        /// The address of the page the person is in, to change: in the launcher opened on the
        /// page, or, with the address bar in the page, in the page's own field.
        OpenAddress,
        NextKind,
        PreviousKind,
        /// The place before the one a new chat opens in (`chat_in`); → at the field's end goes
        /// to the one after.
        PreviousChatPlace,
        RemoveFromHistory,
        AcceptSuggestion
    ]
);

/// ⌘T and ⌘L anywhere; and in the launcher's field, Tab and ⇧Tab through the kinds, ⇧⌫ to forget the row
/// picked, → at the end to take its text, ← at the start and → at the end through where a new chat
/// opens, and the keys that move through the rows, which the field would otherwise take.
pub fn init(cx: &mut App) {
    let field = Some("Launcher > Input");
    cx.bind_keys([
        KeyBinding::new("cmd-t", NewTab, None),
        KeyBinding::new("cmd-l", OpenAddress, None),
        KeyBinding::new("tab", NextKind, field),
        KeyBinding::new("shift-tab", PreviousKind, field),
        KeyBinding::new("shift-delete", RemoveFromHistory, field),
        KeyBinding::new("shift-backspace", RemoveFromHistory, field),
        KeyBinding::new("right", AcceptSuggestion, field),
        KeyBinding::new("left", PreviousChatPlace, field),
    ]);
    crate::list::bind_keys("Launcher > Input", cx);
}

/// The kinds of tab the launcher opens, in the order Tab goes through them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Browser,
    Chat,
    Terminal,
    /// The worktree's Editor: its one tab, shown, or a new one.
    Editor,
    /// The agent desktop's tab: the one there is, shown, or a new one.
    Desktop,
    /// A device's tab, opened as the picker (`docs/devices.md` 8).
    Device,
    /// Not a tab: a worktree, named here and started from the branch the New Worktree dialog
    /// picks.
    Worktree,
}

impl Kind {
    pub const ALL: [Kind; 7] = [
        Kind::Browser,
        Kind::Chat,
        Kind::Terminal,
        Kind::Editor,
        Kind::Desktop,
        Kind::Device,
        Kind::Worktree,
    ];

    /// The kind after this one, or before it, round the ends.
    pub fn step(self, by: isize) -> Kind {
        let at = Self::ALL.iter().position(|kind| *kind == self).unwrap_or(0);
        Self::ALL[crate::list::around(at, by, Self::ALL.len())]
    }

    pub fn label(self) -> &'static str {
        match self {
            Kind::Browser => "Browser",
            Kind::Chat => "Chat",
            Kind::Terminal => "Terminal",
            Kind::Editor => "Editor",
            Kind::Desktop => "Desktop",
            Kind::Device => "Device",
            Kind::Worktree => "Worktree",
        }
    }

    pub fn icon(self) -> IconName {
        match (self, self.pane()) {
            (Kind::Editor, _) => PaneKind::Editor.icon(),
            (_, Some(pane)) => pane.kind().icon(),
            (_, None) => IconName::GitBranchPlus,
        }
    }

    /// What it shows in place of its icon, if anything: the Editor's mark.
    pub fn mark(self) -> Option<Arc<Image>> {
        (self == Kind::Editor).then(crate::browser::editor::mark)
    }

    /// Whether it opens as it is, whatever's typed: the Editor, the agent desktop, a device's
    /// picker.
    pub fn opens_as_it_is(self) -> bool {
        matches!(self, Kind::Editor | Kind::Desktop | Kind::Device)
    }

    /// What the field says with nothing in it.
    pub fn placeholder(self) -> &'static str {
        match self {
            Kind::Browser => "Search or enter address",
            Kind::Chat => "Ask a new chat",
            Kind::Terminal => "Run a command in a new terminal",
            Kind::Editor => "Open the worktree's Editor",
            Kind::Desktop => "Open the agent desktop",
            Kind::Device => "Open an iPhone or iPad simulator",
            Kind::Worktree => "Name a new worktree",
        }
    }

    /// The kind of new pane it opens; the Editor, which a worktree has one of, and a worktree
    /// open none.
    pub fn pane(self) -> Option<NewPane> {
        match self {
            Kind::Browser => Some(NewPane::Browser),
            Kind::Chat => Some(NewPane::Chat),
            Kind::Terminal => Some(NewPane::Terminal),
            Kind::Desktop => Some(NewPane::Desktop),
            Kind::Device => Some(NewPane::Device),
            Kind::Editor | Kind::Worktree => None,
        }
    }
}

/// What the launcher opens where it's opened (`docs/layout.md`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Opens {
    /// Any kind of tab on the branch the person is in, or a worktree of its project: ⌘T's on a
    /// branch's tab, and the + after a branch's tabs.
    Tab,
    /// A browser page only, unpinned in the space shown, and shown: the + after the unpinned
    /// pages asks for it, and ⌘T opens it wherever the person is in no branch. With no kind to
    /// pick, the field is alone.
    UnpinnedPage,
}

impl Opens {
    /// Whether it opens an unpinned page only: a browser page, with no other kind to step to.
    pub fn unpinned(self) -> bool {
        self == Opens::UnpinnedPage
    }
}

/// What ⌘L, or a click on the sidebar's address bar, acts on (`Shared::address_target`).
pub(crate) enum AddressTarget {
    /// The launcher pane the person is in, by its id: its field, where an address is typed.
    Launcher(u64),
    /// The page shown, in `pane`: its address, to change.
    Page { pane: u64, view: Entity<BrowserView> },
    /// No tab shown, as in no branch: a new page, its address ready to type in.
    NewPage,
}

impl Shell {
    /// What the window does with the launcher's actions, wherever the keyboard is: opens it over
    /// the window, for a new tab where the person is or an unpinned page, or, with a page shown,
    /// on that page.
    pub fn handle_launcher(root: Div, cx: &mut Context<Self>) -> Div {
        root.on_action(cx.listener(|this, _: &NewTab, window, cx| this.open_launcher(window, cx)))
            .on_action(cx.listener(|this, _: &NewUnpinnedPage, window, cx| {
                this.open_launcher_on((Opens::UnpinnedPage, None), window, cx);
            }))
            .on_action(
                cx.listener(|this, _: &OpenAddress, window, cx| this.open_address(window, cx)),
            )
    }

    /// Opens a launcher pane in a new tab of the branch the person is in, or, in a launcher pane
    /// already, gives its field the keyboard; in no branch, as with a pinned or an unpinned page
    /// shown or no branch selected, the launcher over the window, for an unpinned page only.
    pub fn open_launcher(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.shared.read(cx).opens_loose(self.win) {
            self.open_launcher_on((Opens::Tab, None), window, cx);
        } else if let Some(pane) = self.shared.read(cx).launcher_entered(self.win) {
            self.enter_launcher((pane, crate::keyboard::Intent::NewTab), window, cx);
        } else {
            self.new_tab(NewPane::Launcher, cx);
        }
    }

    /// ⌘L, or a click on the sidebar's address bar, on what it acts on (`address_target`). On
    /// the page shown, with the address bar in the sidebar, where a page has no toolbar, the
    /// launcher opens on the page; with it in the page, the keyboard goes to the page's own
    /// field, all of it selected (`docs/layout.md`). In a launcher pane, the keyboard goes to its
    /// field, all of it selected. With no tab shown, a new page opens where the person is, its
    /// address ready to type in. On nothing, nothing opens: the key goes on to whatever has the
    /// keyboard, as one the window doesn't take.
    pub fn open_address(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.shared.read(cx).address_target(self.win) {
            None => cx.propagate(),
            Some(AddressTarget::Launcher(pane)) => {
                self.enter_launcher((pane, crate::keyboard::Intent::Address), window, cx);
            }
            Some(AddressTarget::NewPage) => {
                self.open_browser_tab(None, (false, false), None, window, cx);
            }
            Some(AddressTarget::Page { pane, view }) => {
                if crate::settings::get(cx).address_in_sidebar() {
                    let address = view.read(cx).address();
                    let page = view::Page { pane, address };
                    self.open_launcher_on((Opens::Tab, Some(page)), window, cx);
                } else {
                    self.enter_pane(pane, cx);
                    let intent = crate::keyboard::Intent::Address;
                    view.update(cx, |view, cx| view.focus_address(intent, window, cx));
                }
            }
        }
    }

    /// Opens the launcher over the window for what's `asked` for where the person is, on `page`
    /// when it's given (`here::Here::of`). Opened on the Chat kind, it reaches the agent host, which
    /// says where the new chat can open.
    fn open_launcher_on(
        &mut self,
        (asked, page): (Opens, Option<view::Page>),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let here = here::Here::of(self, asked, cx);
        let host = here.host;
        if view::open(cx.entity().downgrade(), here, page, window, cx) == Kind::Chat {
            (self.shared).update(cx, |shared, cx| shared.reach_chats(&host, cx));
        }
    }
}

impl Shared {
    /// What ⌘L, or a click on the sidebar's address bar, acts on, Settings not shown: the
    /// launcher pane the person is in, whose field takes an address; the page shown, whose
    /// address it changes (`Shared::shown_page`); or, with no tab shown at all, a new page, as a
    /// browser's address bar always takes an address. With a tab shown that has no page, a
    /// chat's, a terminal's, the Editor's or a picture's, there's no address to change, and it
    /// acts on nothing.
    pub(crate) fn address_target(&self, by: Win) -> Option<AddressTarget> {
        if matches!(self.workspace.front(by), Some(Front::Settings(_))) {
            return None;
        }
        if self.workspace.tab_shown(by).is_none() {
            return Some(AddressTarget::NewPage);
        }
        if let Some(pane) = self.launcher_entered(by) {
            return Some(AddressTarget::Launcher(pane));
        }
        let view = self.shown_page(by)?;
        Some(AddressTarget::Page {
            pane: self.pane_showing(&view)?,
            view,
        })
    }
}
