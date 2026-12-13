//! What a chat's details card shows, in the window's right sidebar, and whether that's open
//! (`docs/chat.md` 5.3).

use gpui_kit::Action;
use serde::{Deserialize, Serialize};

/// A part of the card a person can do without.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum DetailsItem {
    Worktree,
    Scripts,
    Git,
    Changes,
    Subagents,
    Context,
    Progress,
}

impl DetailsItem {
    pub const ALL: [DetailsItem; 7] = [
        DetailsItem::Worktree,
        DetailsItem::Scripts,
        DetailsItem::Git,
        DetailsItem::Changes,
        DetailsItem::Subagents,
        DetailsItem::Context,
        DetailsItem::Progress,
    ];

    pub fn label(self) -> &'static str {
        match self {
            DetailsItem::Worktree => "Branch and worktree",
            DetailsItem::Scripts => "Project scripts",
            DetailsItem::Git => "Git actions and pull request",
            DetailsItem::Changes => "Changes",
            DetailsItem::Subagents => "Subagents",
            DetailsItem::Context => "Context window",
            DetailsItem::Progress => "Progress",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ChatDetails {
    /// Whether the sidebar is open on it.
    pub open: bool,
    /// What a person turned off of it.
    pub hidden: Vec<DetailsItem>,
    /// How wide a person dragged the sidebar, by its left edge; unset, as wide as it comes.
    pub width: Option<f32>,
    /// Whether its progress is open to the plan's phases, or shows only how far the plan has come.
    pub progress_open: bool,
}

impl Default for ChatDetails {
    fn default() -> Self {
        ChatDetails {
            open: true,
            hidden: Vec::new(),
            width: None,
            progress_open: false,
        }
    }
}

impl ChatDetails {
    pub fn shows(&self, item: DetailsItem) -> bool {
        !self.hidden.contains(&item)
    }

    pub fn flip(&mut self, item: DetailsItem) {
        if self.shows(item) {
            self.hidden.push(item);
        } else {
            self.hidden.retain(|hidden| *hidden != item);
        }
    }
}

/// Turns a part of the details card on or off, from its menu.
#[derive(Clone, Debug, PartialEq, Action)]
#[action(namespace = settings, no_json)]
pub struct FlipDetailsItem(pub DetailsItem);
