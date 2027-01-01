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
//! the theme's colours as the phone takes them and Apple's symbols (`crate::symbol`), and a foot
//! of Liquid Glass.

use std::f32::consts::FRAC_PI_2;
use std::time::Duration;

use gpui_kit::base::motion::{Spring, spring};
use gpui_kit::{App, Div, ElementId, Hsla, Stateful, Styled, Window, px, radians};

use crate::shell::selectable;
use crate::symbol::{Symbol, Weight, symbol};
use crate::theme::{self, Palette, solid, thin, on_mac};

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
const INSET: f32 = on_mac(17.5);
/// A pill's room round what it holds, and its corners: a row's, and that room.
const PILL_PADDING: f32 = 4.;
const PILL_ROUNDED: f32 = ROUNDED + PILL_PADDING;
/// The chevron that folds a project's worktrees away and a worktree's tabs, and how it turns: on
/// a quick spring that settles with barely a give, as the apps' `snappy` does.
const FOLD: f32 = on_mac(12.5);
const FOLD_TURN: Spring = Spring::new(Duration::from_millis(500)).with_damping(0.85);

/// The colours the sidebar is drawn in, the theme's as the phone takes them
/// (`koyo-swift/KoyoKit/Sources/KoyoKit/Design/Palette.swift`): the palette's, its selected for the
/// tab shown and the branch selected, its hover for what's under the pointer or takes what's in
/// hand, its hairline round a card and a pill and between a card's rows, and its muted for words
/// that say less; and those the palette hasn't.
#[derive(Clone, Copy)]
pub(crate) struct Look {
    pub p: Palette,
    /// The card a worktree's tabs' rows are on, as the phone's (`rows.rs`), and what else is raised
    /// off the rail: the address bar, and what the pinned pages' tiles are on.
    pub card: Hsla,
    /// The chevron a card's row ends with.
    pub chevron: Hsla,
    /// The shades of a tab's badge (`badge.rs`).
    pub face: badge::Shades,
}

impl Look {
    /// The sidebar's colours under the theme of the appearance on screen.
    pub fn of(cx: &App) -> Look {
        let ui = theme::current(cx).ui();
        Look {
            p: theme::palette(cx),
            card: solid(ui.card),
            chevron: thin(ui.text, 0.4),
            face: badge::Shades::of(&ui),
        }
    }

    /// `row` on the rail, or a worktree's card: the pill while it's `selected`, the tab shown or
    /// the branch selected, and lit under the pointer otherwise.
    pub fn lit(self, row: Stateful<Div>, selected: bool) -> Stateful<Div> {
        selectable(row, selected, (self.p.selected, self.p.hover))
    }
}

/// `element` as a pill: what holds the pinned pages' tiles, and each project with its branches
/// and their tabs, in the card's shade with a faint edge, round what it holds (`docs/sidebar.md`
/// 11.2). What's in it has no fill of its own but the one shown, lit inside it.
fn pill<E: Styled>(element: E, look: Look) -> E {
    element
        .p(px(PILL_PADDING))
        .rounded(px(PILL_ROUNDED))
        .bg(look.card)
        .border_1()
        .border_color(look.p.hairline)
}

/// The chevron that folds away what's under a project's name or a worktree's header, pointing
/// down while it's open and turning a quarter back as it's `folded`, known by `id` as it turns.
fn fold_chevron(id: impl Into<ElementId>, folded: bool, window: &mut Window, cx: &mut App) -> Symbol {
    let angle = spring(id.into(), if folded { -FRAC_PI_2 } else { 0. }, FOLD_TURN, window, cx);
    symbol("chevron.down", FOLD).weight(Weight::Semibold).rotate(radians(angle))
}

