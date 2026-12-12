//! What a call reaches: its operation's own [`Reach`] joined with what its input names
//! ([`Command::reach`](crate::Command::reach)). Every input says what its fields name, each
//! destructured in full with no `..`, so a new kind or field can't compile without a word on
//! its reach.

use crate::Reach;
use crate::ops::activity::ActivityListInput;
use crate::ops::app::{LayoutSetInput, SettingsOpenInput};
use crate::ops::browser::{
    BrowserClaimInput, BrowserClickInput, BrowserDialogInput, BrowserDuplicateInput,
    BrowserEvalInput, BrowserGoInput, BrowserHeardInput, BrowserNavigateInput,
    BrowserPressKeyInput, BrowserReadInput, BrowserScreenshotInput, BrowserScrollInput,
    BrowserSnapshotInput, BrowserTypeInput, BrowserUploadInput, BrowserViewportInput,
    BrowserWaitInput, PageInput,
};
use crate::ops::chat::{
    ChatChoicesInput, ChatCreateInput, ChatInput, ChatListInput, ChatReadInput, ChatSendInput,
    ChatSetInput,
};
use crate::ops::desktop::{
    DesktopClickInput, DesktopCloseInput, DesktopDragInput, DesktopFocusInput, DesktopKeyInput,
    DesktopMoveInput, DesktopOpenInput, DesktopScreenshotInput, DesktopScrollInput,
    DesktopSnapshotInput, DesktopTakeFocusInput, DesktopTypeInput, DesktopWaitInput,
};
use crate::ops::device::{
    DeviceButtonInput, DeviceInstallInput, DeviceKeyInput, DeviceLaunchInput, DeviceOpenInput,
    DeviceOpenUrlInput, DevicePinchInput, DeviceRotateInput, DeviceScreenshotInput,
    DeviceScrollInput, DeviceSnapshotInput, DeviceSwipeInput, DeviceTapInput, DeviceTerminateInput,
    DeviceTypeInput, DeviceWaitInput, Which,
};
use crate::ops::file::{ChangesOpenInput, FileOpenInput, FileSaveInput};
use crate::ops::pane::{PaneInput, PaneResizeInput, PaneSplitInput};
use crate::ops::project::{ProjectAddInput, ProjectInput, ProjectMoveInput};
use crate::ops::settings::SettingsSetInput;
use crate::ops::shared::{NoInput, PaneKind};
use crate::ops::tab::{CloseInput, TabListInput, TabMoveInput, TabOpenInput, TabSelectInput};
use crate::ops::worktree::{
    WorktreeBranchesInput, WorktreeCreateInput, WorktreeDeleteInput, WorktreeSelectInput,
};

/// What an input's fields name beyond Koyo's window.
pub(crate) trait Names {
    /// The reach its fields name, [`Reach::Window`] when it's no more than its operation's.
    fn reach(&self) -> Reach;
}

impl PaneKind {
    /// What a pane of this kind reaches: the agent desktop and a device are this Mac's own,
    /// an editor and the changes its files, a page its browser engine.
    pub fn reach(self) -> Reach {
        match self {
            PaneKind::Terminal | PaneKind::Chat | PaneKind::Launcher => Reach::Window,
            PaneKind::Browser => Reach::Browser,
            PaneKind::Editor | PaneKind::Changes => Reach::Disk,
            PaneKind::Desktop | PaneKind::Device => Reach::Mac,
        }
    }
}

impl Names for TabOpenInput {
    fn reach(&self) -> Reach {
        let TabOpenInput {
            worktree: _,
            kind,
            url: _,
            viewport: _,
            file: _,
            line: _,
            column: _,
            terminal: _,
            name: _,
            command: _,
            place: _,
            select: _,
        } = self;
        kind.reach()
    }
}

impl Names for PaneSplitInput {
    /// The new pane's kind; moving a pane names none.
    fn reach(&self) -> Reach {
        let PaneSplitInput {
            pane: _,
            edge: _,
            move_pane: _,
            kind,
            url: _,
            viewport: _,
            file: _,
            line: _,
            column: _,
            terminal: _,
            name: _,
            command: _,
            select: _,
        } = self;
        kind.map_or(Reach::Window, PaneKind::reach)
    }
}

impl Names for SettingsSetInput {
    /// Where this Mac's worktrees go is a folder of its disk; every other setting is the
    /// window's.
    fn reach(&self) -> Reach {
        let SettingsSetInput {
            appearance: _,
            tabs: _,
            address_bar: _,
            loose_pages: _,
            preview_files: _,
            save_scope: _,
            inlay_hints: _,
            semantic_colouring: _,
            sidebar_open_on_launch: _,
            worktrees_dir,
            branch_prefix: _,
            most_language_servers: _,
            stop_idle_language_servers: _,
            sidebar_width: _,
            devtools: _,
        } = self;
        if worktrees_dir.is_some() {
            Reach::Disk
        } else {
            Reach::Window
        }
    }
}

/// Inputs whose fields name nothing beyond their operation's own reach, each with every
/// field.
macro_rules! no_more {
    ($($input:ident { $($field:ident),* })+) => {
        $(
            impl Names for $input {
                fn reach(&self) -> Reach {
                    let $input { $($field: _),* } = self;
                    Reach::Window
                }
            }
        )+
    };
}

no_more! {
    ActivityListInput { limit }
    BrowserClaimInput { pane, takeover, reason }
    BrowserClickInput { pane, element, selector, x, y, button, click_count }
    BrowserDialogInput { pane, action, text }
    BrowserDuplicateInput { pane, reason }
    BrowserEvalInput { pane, expression, await_promise }
    BrowserGoInput { pane, action }
    BrowserHeardInput { pane, clear }
    BrowserNavigateInput { pane, url, wait, timeout_ms }
    BrowserPressKeyInput { pane, key }
    BrowserReadInput { pane, format, selector, limit }
    BrowserScreenshotInput { pane, full_page, format }
    BrowserScrollInput { pane, dx, dy, element, selector }
    BrowserSnapshotInput { pane, interactive }
    BrowserTypeInput { pane, element, selector, text, clear, submit }
    BrowserUploadInput { pane, paths, element, selector }
    BrowserViewportInput { pane, device, width, height, scale, mobile, touch, user_agent, orientation, zoom, fill, screenshot }
    BrowserWaitInput { pane, until, value, timeout_ms }
    ChangesOpenInput { worktree, select }
    ChatChoicesInput { worktree, provider }
    ChatCreateInput { worktree, text, provider, model, effort, mode, fast, plan, select }
    ChatInput { chat }
    ChatListInput { worktree, all }
    ChatReadInput { chat, turns }
    ChatSendInput { chat, text, queue }
    ChatSetInput { chat, model, effort, mode, fast, plan }
    CloseInput { pane, discard }
    DesktopClickInput { element, x, y, window, button, count, modifiers }
    DesktopCloseInput { window, pid }
    DesktopDragInput { from, to, window }
    DesktopFocusInput { window }
    DesktopKeyInput { keys, window }
    DesktopMoveInput { element, x, y, window }
    DesktopOpenInput { app, file, args, persons_own, consent }
    DesktopScreenshotInput { window, scale }
    DesktopScrollInput { element, x, y, window, dx, dy }
    DesktopSnapshotInput { window, interactive, menus }
    DesktopTakeFocusInput { window, consent }
    DesktopTypeInput { text, element, replace }
    DesktopWaitInput { quiet_ms, timeout_ms }
    DeviceButtonInput { device, pane, button }
    DeviceInstallInput { device, pane, path }
    DeviceKeyInput { device, pane, combo }
    DeviceLaunchInput { device, pane, bundle, arguments }
    DeviceOpenInput { device, model }
    DeviceOpenUrlInput { device, pane, url }
    DevicePinchInput { device, pane, r#ref, x, y, scale, degrees, ms }
    DeviceRotateInput { device, pane, to }
    DeviceScreenshotInput { device, pane, scale }
    DeviceScrollInput { device, pane, r#ref, x, y, dx, dy }
    DeviceSnapshotInput { device, pane, source }
    DeviceSwipeInput { device, pane, r#ref, x, y, to_x, to_y, ms, fingers }
    DeviceTapInput { device, pane, r#ref, x, y, count, hold_ms, fingers }
    DeviceTerminateInput { device, pane, bundle }
    DeviceTypeInput { device, pane, text, into }
    DeviceWaitInput { device, pane, quiet_ms, timeout_ms }
    FileOpenInput { path, line, column, worktree, preview, split, select }
    FileSaveInput { pane, all }
    LayoutSetInput { sidebar, right_panel, bottom_panel }
    NoInput {}
    PageInput { pane }
    PaneInput { pane }
    PaneResizeInput { pane, ratio }
    ProjectAddInput { path, select }
    ProjectInput { project }
    ProjectMoveInput { project, to }
    SettingsOpenInput { page }
    TabListInput { worktree, all }
    TabMoveInput { pane, to }
    TabSelectInput { pane, worktree, index }
    Which { device, pane }
    WorktreeBranchesInput { project }
    WorktreeCreateInput { project, name, base, existing, select }
    WorktreeDeleteInput { worktree, force }
    WorktreeSelectInput { worktree, project }
}
