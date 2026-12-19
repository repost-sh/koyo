//! The sidebar on the window's glass (`docs/layout.md`, Sidebar; `docs/sidebar.md`): its frame
//! (`frame.rs`); the projects' rows and their branches' rows (`projects.rs`, `branches.rs`), dimmed
//! where another window holds them whole (`away.rs`); the tabs, while **Tabs** puts them here
//! (`tab_rows.rs`): the pinned pages' tiles (`pinned.rs`), the unpinned pages' rows (`unpinned.rs`)
//! and each branch's tabs' rows (`rows.rs`), each with its badge (`badge.rs`); the address bar with
//! back, forward and reload (`address.rs`); and the foot with the spaces' marks (`foot.rs`). The
//! top rail is made of some of the same pieces (`shell/top_rail.rs`), and what the spaces do is
//! `shell/spaces.rs`.
//!
//! It reads as the home list of Koyo's own apps for the phone and the Mac does
//! (`koyo-swift/KoyoKit/Sources/KoyoKit/Home`), at the Mac's sizes: a project's name over its
//! worktrees, each a header over its tabs' rows on a card, with the same type, room, badges,
//! shades and Apple's symbols (`crate::symbol`), and a foot of Liquid Glass.

use std::f32::consts::FRAC_PI_2;
use std::time::Duration;

use gpui_kit::base::motion::{Spring, spring};
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::{
    App, Div, ElementId, Hsla, InteractiveElement, Stateful, Styled, Window, px, radians, rgb,
    rgba,
};

use crate::shell::selectable;
use crate::symbol::{Symbol, Weight, symbol};
use crate::theme::{self, Palette, gray};

mod address;
mod away;
mod badge;
mod branches;
mod card;
mod edge_fade;
pub(crate) mod foot;
mod frame;
mod hover;
mod mark_drag;
pub(crate) mod pinned;
mod projects;
pub(crate) mod rows;
mod tab_rows;
#[cfg(test)]
mod tests;
pub(crate) mod unpinned;
#[cfg(feature = "visual-check")]
pub mod visual;

pub use address::Top;
pub use frame::{SidebarFrame, SidebarResize, slide_out};
pub use hover::Hover;
pub use projects::sidebar;

/// The corners of a tile and a row alike.
pub(in crate::shell) const ROUNDED: f32 = 10.;
/// How far in from a row's start what's in it starts: a project's name, a worktree's glyph and
/// a tab's badge, one over the other.
const INSET: f32 = 14.5;
/// A pill's room round what it holds, and its corners: a row's, and that room.
const PILL_PADDING: f32 = 4.;
const PILL_ROUNDED: f32 = ROUNDED + PILL_PADDING;
/// The chevron that folds a project's worktrees away and a worktree's tabs, and how it turns: on
/// a quick spring that settles with barely a give, as the apps' `snappy` does.
const FOLD: f32 = 10.;
const FOLD_TURN: Spring = Spring::new(Duration::from_millis(500)).with_damping(0.85);

/// The shades the sidebar lays on the glass, as the panes' islands are laid on it: white in the
/// dark, black in the light, the tab shown a pill of it; and the phone's own card, hairline and
/// chevron for a worktree's rows.
#[derive(Clone, Copy)]
pub(crate) struct Look {
    pub p: Palette,
    /// The address bar.
    pub field: Hsla,
    pub tile: Hsla,
    pub tile_hover: Hsla,
    pub tile_selected: Hsla,
    /// The tab shown, and the branch selected.
    pub pill: Hsla,
    /// A row under the pointer, or under what it takes as that's in hand: a tab's, an unpinned
    /// page's, a project's, a branch's.
    pub row_hover: Hsla,
    /// The faint edge round a pill.
    pub edge: Hsla,
    /// What's said in the sidebar beside the rows rather than as one: the pinned pages' zone and
    /// the unpinned pages' strip, and their dashes.
    pub label: Hsla,
    /// Words that say less, as the apps' muted grey: a worktree's header, what a row says after
    /// its title, a project's menu and its chevron.
    pub muted: Hsla,
    /// The card a worktree's tabs' rows are on, as the phone's (`rows.rs`): its fill, the
    /// hairline round it and between its rows, and the chevron a row ends with.
    pub card: Hsla,
    pub hairline: Hsla,
    pub chevron: Hsla,
    /// The shades of a tab's badge (`badge.rs`).
    pub face: badge::Shades,
}

impl Look {
    pub fn of(cx: &App) -> Look {
        let p = theme::palette(cx);
        if cx.theme().mode.is_dark() {
            Look {
                p,
                field: gray(1., 0.07),
                tile: gray(1., 0.06),
                tile_hover: gray(1., 0.1),
                tile_selected: gray(1., 0.16),
                pill: gray(1., 0.09),
                row_hover: gray(1., 0.05),
                edge: gray(1., 0.07),
                label: gray(1., 0.5),
                muted: rgb(0x008E_9398).into(),
                card: rgb(0x001E_2023).into(),
                hairline: rgb(0x003A_3C40).into(),
                chevron: rgb(0x006C_7075).into(),
                face: badge::Shades::dark(),
            }
        } else {
            Look {
                p,
                field: gray(0., 0.05),
                tile: gray(0., 0.04),
                tile_hover: gray(0., 0.07),
                tile_selected: gray(0., 0.11),
                pill: gray(0., 0.07),
                row_hover: gray(0., 0.04),
                edge: gray(0., 0.05),
                label: gray(0., 0.5),
                muted: rgba(0x3C3C_4399).into(),
                card: rgb(0x00FF_FFFF).into(),
                hairline: rgba(0x3C3C_434A).into(),
                chevron: rgba(0x3C3C_434D).into(),
                face: badge::Shades::light(),
            }
        }
    }

    /// `row` on the glass, or a worktree's card: the pill while it's `selected`, the tab shown or
    /// the branch selected, and lit under the pointer otherwise.
    pub fn lit(self, row: Stateful<Div>, selected: bool) -> Stateful<Div> {
        selectable(row, selected, (self.pill, self.row_hover))
    }

}

/// `element` as a pill: what holds the pinned pages' tiles, and each project with its branches
/// and their tabs, in the tile shade with a faint edge, round what it holds (`docs/sidebar.md`
/// 11.2). What's in it has no fill of its own but the one shown, lit inside it.
fn pill<E: Styled>(element: E, look: Look) -> E {
    element
        .p(px(PILL_PADDING))
        .rounded(px(PILL_ROUNDED))
        .bg(look.tile)
        .border_1()
        .border_color(look.edge)
}

/// `element` unseen until the pointer's on its `group`, a row's: a row's × and buttons.
fn shown_on_hover<E: InteractiveElement + Styled>(element: E, group: &'static str) -> E {
    element.opacity(0.).group_hover(group, |style| style.opacity(1.))
}

/// The chevron that folds away what's under a project's name or a worktree's header, pointing
/// down while it's open and turning a quarter back as it's `folded`, known by `id` as it turns.
fn fold_chevron(id: impl Into<ElementId>, folded: bool, window: &mut Window, cx: &mut App) -> Symbol {
    let angle = spring(id.into(), if folded { -FRAC_PI_2 } else { 0. }, FOLD_TURN, window, cx);
    symbol("chevron.down", FOLD).weight(Weight::Semibold).rotate(radians(angle))
}

