//! Settings a menu's row sets when it's picked, each an action carrying the choice.

use gpui_kit::Action;

use super::BranchPrefix;

/// Picks what new branches are named under, from a menu.
#[derive(Clone, Debug, PartialEq, Action)]
#[action(namespace = settings, no_json)]
pub struct SetBranchPrefix(pub BranchPrefix);
