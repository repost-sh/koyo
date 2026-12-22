//! The kinds of pane there are, and the kinds a tab opens empty as.

use gpui_kit::assets::IconName;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PaneKind {
    Chat,
    Terminal,
    /// A checkout's terminal group (`terminal_group.rs`).
    TerminalGroup,
    Browser,
    /// The checkout's Editor, VS Code's workbench (`crate::editor`): one at most on each
    /// checkout.
    Editor,
    /// A picture, a drawing or a PDF, shown as what it is (`crate::viewer`).
    Viewer,
    /// The agent desktop (`docs/agent-desktop.md` 9).
    Desktop,
    /// A device, or the picker until one is chosen (`docs/devices.md`): one tab per device.
    Device,
    /// A new tab not yet anything: the launcher, whose pick takes its place.
    Launcher,
}

impl PaneKind {
    /// The title a pane of this kind has until what it shows names it.
    pub(crate) fn new_tab_title(self) -> &'static str {
        match self {
            PaneKind::Chat => "New chat",
            PaneKind::Terminal => "Terminal",
            PaneKind::TerminalGroup => "Terminals",
            PaneKind::Browser => "New tab",
            PaneKind::Editor => "Editor",
            PaneKind::Viewer => "File",
            PaneKind::Desktop => "Agent desktop",
            PaneKind::Device => "Devices",
            PaneKind::Launcher => "New Tab",
        }
    }

    pub fn icon(self) -> IconName {
        match self {
            PaneKind::Chat => IconName::MessageSquare,
            PaneKind::Terminal | PaneKind::TerminalGroup => IconName::SquareTerminal,
            PaneKind::Browser => IconName::Globe,
            PaneKind::Editor => IconName::SquareCode,
            PaneKind::Viewer => IconName::FileImage,
            PaneKind::Desktop => IconName::Bot,
            PaneKind::Device => IconName::Smartphone,
            PaneKind::Launcher => IconName::Plus,
        }
    }

    /// The Apple symbol it's shown by where the sidebar draws it (`crate::symbol`), as the Mac's
    /// own app names it: a chat's bubble, a terminal, a page's globe, a file, New Tab's +.
    pub fn symbol(self) -> &'static str {
        match self {
            PaneKind::Chat => "bubble.left",
            PaneKind::Terminal | PaneKind::TerminalGroup => "terminal",
            PaneKind::Browser => "globe",
            PaneKind::Editor => "chevron.left.forwardslash.chevron.right",
            PaneKind::Viewer => "doc",
            PaneKind::Desktop => "desktopcomputer",
            PaneKind::Device => "iphone",
            PaneKind::Launcher => "plus",
        }
    }
}

/// The kinds of pane a tab opens empty as, from a menu, a key or the launcher (`Pane::new`).
/// The Editor isn't one: a checkout has one at most, which `Shell::edit` shows; nor is a
/// viewer, which always shows a file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NewPane {
    Chat,
    Terminal,
    Browser,
    Desktop,
    Device,
    Launcher,
}

impl NewPane {
    /// Every kind, as declared.
    #[cfg(test)]
    pub const ALL: [NewPane; 6] = [
        NewPane::Chat,
        NewPane::Terminal,
        NewPane::Browser,
        NewPane::Desktop,
        NewPane::Device,
        NewPane::Launcher,
    ];

    /// The kind of pane it opens.
    pub fn kind(self) -> PaneKind {
        match self {
            NewPane::Chat => PaneKind::Chat,
            NewPane::Terminal => PaneKind::Terminal,
            NewPane::Browser => PaneKind::Browser,
            NewPane::Desktop => PaneKind::Desktop,
            NewPane::Device => PaneKind::Device,
            NewPane::Launcher => PaneKind::Launcher,
        }
    }
}
