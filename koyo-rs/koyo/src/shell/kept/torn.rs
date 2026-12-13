//! The windows torn off, kept with the main window: each with the window it was torn off, the
//! project it lists, by its key, whether it holds that project or a worktree of it whole
//! ([`KeptHolds`]), the worktree it has selected, by its id, and where it is on screen; and on
//! each worktree, the tabs each holds and the one it shows ([`KeptHeld`]). Each opens again as the
//! window comes back from the file, where it was, with a number of its own then; one whose tabs
//! are all gone doesn't, and what's left of it is the main window's.

use gpui_kit::{App, Bounds, Context, DisplayId, Window, WindowBounds, point, px, size};
use serde::{Deserialize, Serialize};

use super::{KeptWorktree, Shared};
use crate::model::{BranchUnit, Whole, Win};
use crate::place::{Key, WorktreeId};
use crate::shell::Shell;
use crate::shell::torn::{inside, open_torn};

/// A window torn off another, as it's kept.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct KeptTorn {
    /// What the checkouts' tabs it holds know it by in the file.
    pub number: u64,
    /// The window it was torn off, by its number in the file; left out for the main window.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<u64>,
    /// The project it lists, by its key.
    pub project: Key,
    /// What it holds whole besides the tabs it holds; left out when it holds tabs alone.
    #[serde(default, skip_serializing_if = "tabs_alone")]
    pub holds: KeptHolds,
    /// The worktree it has selected, by its id; left out when it has none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checkout: Option<WorktreeId>,
    pub frame: KeptFrame,
}

/// A window torn off another that lists no project, holding loose pages alone, as it's kept: the
/// pages it holds say so by its number (`KeptLoose::window`). It opens again as the app comes back,
/// where it was, with a number of its own then, while it holds a page that does.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct KeptPages {
    /// What the loose pages it holds know it by in the file.
    pub number: u64,
    /// The window it was torn off, by its number in the file; left out for the main window.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<u64>,
    pub frame: KeptFrame,
}

/// What a window torn off holds whole besides the tabs it holds, as it's kept.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum KeptHolds {
    /// Nothing: tabs alone.
    #[default]
    Tabs,
    /// Its project, with every worktree and tab on it.
    Project,
    /// The checkout it has selected, with every tab on it.
    Checkout,
}

#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde's skip_serializing_if passes the field by reference"
)]
fn tabs_alone(holds: &KeptHolds) -> bool {
    *holds == KeptHolds::Tabs
}

/// The tabs on a checkout a window torn off holds.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeptHeld {
    /// The window, by its number among the windows kept.
    pub window: u64,
    /// Its tabs, by their places among the checkout's.
    pub tabs: Vec<usize>,
    /// The one it shows, by its place among the checkout's.
    pub shown: usize,
}

/// Where a window is on screen.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct KeptFrame {
    pub fills: Fills,
    /// Where it is, or comes back to once it no longer fills its screen, in points from its
    /// screen's top left.
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    /// Its screen, by the UUID macOS gives it; left out when it has none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub screen: Option<String>,
}

/// How much of its screen a window fills.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Fills {
    Windowed,
    Maximized,
    FullScreen,
}

impl KeptFrame {
    /// Where `window` is now.
    fn of(window: &Window, cx: &App) -> Self {
        let (fills, at) = match window.window_bounds() {
            WindowBounds::Windowed(at) => (Fills::Windowed, at),
            WindowBounds::Maximized(at) => (Fills::Maximized, at),
            WindowBounds::Fullscreen(at) => (Fills::FullScreen, at),
        };
        let screen = window.display(cx).and_then(|display| display.uuid().ok());
        KeptFrame {
            fills,
            x: at.origin.x.into(),
            y: at.origin.y.into(),
            width: at.size.width.into(),
            height: at.size.height.into(),
            screen: screen.map(|uuid| uuid.to_string()),
        }
    }

    /// Where a window opens to be where it was: on its screen while that's connected, or else
    /// on the main one, inside the part of it windows fill, the menu bar and the Dock left out.
    pub(super) fn placed(&self, cx: &App) -> (WindowBounds, Option<DisplayId>) {
        let screen = self.screen.as_deref();
        let display = (cx.displays().into_iter()).find(|display| {
            (display.uuid()).is_ok_and(|uuid| screen == Some(uuid.to_string().as_str()))
        });
        let was = Bounds::new(
            point(px(self.x), px(self.y)),
            size(px(self.width), px(self.height)),
        );
        let at = (display.clone().or_else(|| cx.primary_display())).map_or(was, |on| {
            let (whole, fills) = (on.bounds(), on.visible_bounds());
            inside(was, Bounds::new(fills.origin - whole.origin, fills.size))
        });
        let bounds = match self.fills {
            Fills::Windowed => WindowBounds::Windowed(at),
            Fills::Maximized => WindowBounds::Maximized(at),
            Fills::FullScreen => WindowBounds::Fullscreen(at),
        };
        (bounds, display.map(|display| display.id()))
    }
}

impl Shell {
    /// Has the shared state keep where this window is, if it was torn off, for it to open there
    /// again: as it opens, and each time it moves or changes size. The main window opens where
    /// the app puts it.
    pub(in crate::shell) fn note_frame(&self, window: &Window, cx: &mut Context<Self>) {
        let Win::Torn(number) = self.win else {
            return;
        };
        let frame = KeptFrame::of(window, cx);
        (self.shared).update(cx, |shared, cx| shared.torn_moved(number, frame, cx));
    }
}

impl Shared {
    /// The window torn off with `number` is at `frame` now.
    fn torn_moved(&mut self, number: u64, frame: KeptFrame, cx: &mut Context<Self>) {
        let frames = &mut self.kept.frames;
        match frames.iter_mut().find(|(torn, _)| *torn == number) {
            Some((_, kept)) if *kept == frame => return,
            Some((_, kept)) => *kept = frame,
            None => frames.push((number, frame)),
        }
        self.keep_window(cx);
    }

    /// The window torn off with `number` closed: where it was goes with it.
    pub(in crate::shell) fn forget_frame(&mut self, number: u64) {
        self.kept.frames.retain(|(torn, _)| *torn != number);
    }

    /// What's kept of the tabs on `unit` each window torn off holds, `kept` being the tabs kept
    /// with their places on it: for each window holding any, their places among those kept and
    /// the one it shows, or, that one not kept, the one of its own before it, or its first.
    pub(super) fn kept_held<T>(&self, unit: &BranchUnit, kept: &[(usize, T)]) -> Vec<KeptHeld> {
        let torn = self.workspace.torn_windows().iter();
        torn.filter_map(|torn| {
            let by = Win::Torn(torn.number);
            let tabs: Vec<usize> = (kept.iter().enumerate())
                .filter(|(_, (at, _))| unit.held(*at) == Some(by))
                .map(|(place, _)| place)
                .collect();
            let shown_at = unit.shown(by)?;
            let before = tabs.iter().rev().find(|place| kept[**place].0 <= shown_at);
            let shown = *before.or(tabs.first())?;
            Some(KeptHeld {
                window: torn.number,
                tabs,
                shown,
            })
        })
        .collect()
    }

    /// The windows torn off as they're kept: the windows open, each where it last was. A tab
    /// held by no window kept is the main window's.
    pub(super) fn kept_torn(&self) -> Vec<KeptTorn> {
        let workspace = &self.workspace;
        (workspace.torn_windows().iter())
            .filter_map(|torn| {
                let (_, frame) = (self.kept.frames.iter()).find(|(at, _)| *at == torn.number)?;
                let by = Win::Torn(torn.number);
                let key = torn.project.as_ref()?;
                let project = &workspace.projects[workspace.project_index(key)?];
                let holds = match torn.whole {
                    Whole::Tabs => KeptHolds::Tabs,
                    Whole::Project => KeptHolds::Project,
                    Whole::Checkout(_) => KeptHolds::Checkout,
                };
                Some(KeptTorn {
                    number: torn.number,
                    from: torn.from.torn(),
                    project: key.clone(),
                    holds,
                    checkout: project.branch(by).map(|unit| unit.id.clone()),
                    frame: frame.clone(),
                })
            })
            .collect()
    }

    /// Opens again each window torn off of `torn`, as the file kept them, that still holds
    /// something: the project or a worktree of it whole, or a tab of `back`, the worktrees coming
    /// back each with the places of its tabs that do; torn off the window it was, as that's open
    /// again before it, or else off the main window. The rest don't come back. What each is now,
    /// by its number in the file.
    pub(super) fn torn_back(
        &mut self,
        torn: Vec<KeptTorn>,
        back: &[(&KeptWorktree, Vec<usize>)],
        cx: &mut Context<Self>,
    ) -> Vec<(u64, Win)> {
        let holds_a_tab = |number: u64| {
            back.iter().any(|(worktree, places)| {
                (worktree.held.iter()).any(|held| {
                    held.window == number && held.tabs.iter().any(|tab| places.contains(tab))
                })
            })
        };
        let mut now = Vec::new();
        for kept in torn {
            let Some(project) = self.workspace.project_index(&kept.project) else {
                continue;
            };
            let selected = (kept.checkout.as_ref())
                .and_then(|id| self.workspace.unit_of(id))
                .filter(|(at, _)| *at == project)
                .map(|(_, branch)| branch);
            let whole = match (kept.holds, &kept.checkout) {
                (KeptHolds::Tabs, _) if !holds_a_tab(kept.number) => continue,
                (KeptHolds::Tabs, _) => Whole::Tabs,
                (KeptHolds::Project, _) => Whole::Project,
                (KeptHolds::Checkout, Some(checkout)) => Whole::Checkout(checkout.clone()),
                (KeptHolds::Checkout, None) => continue,
            };
            let from = (kept.from)
                .and_then(|was| now.iter().find(|(kept, _)| *kept == was))
                .map_or(Win::Main, |(_, by)| *by);
            let Some(number) = self.workspace.reopen_torn(from, project, whole) else {
                continue;
            };
            let by = Win::Torn(number);
            if let Some(branch) = selected {
                self.workspace.select_branch(by, project, branch);
            }
            self.kept.frames.push((number, kept.frame.clone()));
            now.push((kept.number, by));
            let shared = cx.entity();
            cx.defer(move |cx| {
                let placed = kept.frame.placed(cx);
                open_torn(&shared, number, placed, None, cx);
            });
        }
        now
    }

    /// The windows torn off that hold loose pages alone, as they're kept: each where it last was,
    /// by its number, which the loose pages it holds know it by.
    pub(super) fn kept_page_windows(&self) -> Vec<KeptPages> {
        let pages = self
            .workspace
            .torn_windows()
            .iter()
            .filter(|torn| torn.project.is_none());
        pages
            .filter_map(|torn| {
                let (_, frame) = (self.kept.frames.iter()).find(|(at, _)| *at == torn.number)?;
                Some(KeptPages {
                    number: torn.number,
                    from: torn.from.torn(),
                    frame: frame.clone(),
                })
            })
            .collect()
    }

    /// Opens again each window kept that held loose pages alone, `kept`, that holds a page coming
    /// back as `holds` says: where it was, torn off the window it was, as that's open again before
    /// it, or else off the main window. What each is now, by its number in the file.
    pub(super) fn page_windows_back(
        &mut self,
        kept: Vec<KeptPages>,
        holds: impl Fn(u64) -> bool,
        cx: &mut Context<Self>,
    ) -> Vec<(u64, Win)> {
        let mut now: Vec<(u64, Win)> = Vec::new();
        for kept in kept.into_iter().filter(|kept| holds(kept.number)) {
            let from = (kept.from)
                .and_then(|was| now.iter().find(|(kept, _)| *kept == was))
                .map_or(Win::Main, |(_, by)| *by);
            let number = self.workspace.reopen_pages_window(from);
            self.kept.frames.push((number, kept.frame.clone()));
            now.push((kept.number, Win::Torn(number)));
            let shared = cx.entity();
            cx.defer(move |cx| {
                let placed = kept.frame.placed(cx);
                open_torn(&shared, number, placed, None, cx);
            });
        }
        now
    }
}
