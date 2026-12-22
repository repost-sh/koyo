//! The panes of a tab: moved into a split, detached and closed.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::shared::{Closed, Edge, PaneId, PanePlace};
use super::tab::CloseInput;
use crate::{Hints, Operation, Scope};

/// The pane to move, and where.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PaneSplitInput {
    /// The pane to split, from `tab_list`.
    pub pane: PaneId,
    /// The side of `pane` the other pane goes on.
    pub edge: Edge,
    /// The pane to move there, taken from its tab, on the same worktree.
    #[serde(rename = "move")]
    pub move_pane: PaneId,
    /// Switch the person's window to it. Only when they asked to see it.
    #[serde(default, skip_serializing_if = "super::shared::is_false")]
    pub select: bool,
}

/// `pane_split`: a pane moved beside another.
#[derive(Debug)]
pub struct PaneSplit;

impl Operation for PaneSplit {
    const NAME: &'static str = "pane_split";
    const TITLE: &'static str = "Move a pane into a split";
    const SUBJECT: &'static [&'static str] = &["pane"];
    const SCOPE: Scope = Scope::Navigate;
    const DESCRIPTION: &'static str = "Moves the pane `move` out of its tab to beside `pane`, on its `edge`. To open something new there, use tab_open's `split`.";
    const HINTS: Hints = Hints::CHANGE;
    type Input = PaneSplitInput;
    type Output = PanePlace;

    fn summary(output: &PanePlace) -> String {
        format!("Placed {}", output.summary())
    }
}

/// A pane to act on.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PaneInput {
    /// The pane, from `tab_list`.
    pub pane: PaneId,
}

/// A pane to take out into a tab of its own, or one terminal of it, a terminal group.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PaneDetachInput {
    /// The pane, from `tab_list`.
    pub pane: PaneId,
    /// One of the pane's terminals when it's a terminal group, by its handle (`term_…`, as
    /// `tab_list` lists them in its `terminals`): that terminal goes into a tab of its own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub terminal: Option<String>,
}

/// `pane_detach`: a pane into a tab of its own.
#[derive(Debug)]
pub struct PaneDetach;

impl Operation for PaneDetach {
    const NAME: &'static str = "pane_detach";
    const TITLE: &'static str = "Detach pane";
    const SUBJECT: &'static [&'static str] = &["pane"];
    const SCOPE: Scope = Scope::Navigate;
    const DESCRIPTION: &'static str = "Moves `pane` out of its split into a tab of its own, right after its old tab, and shows it. With `terminal`, one of a terminal group's terminals, takes that terminal out of the group into a tab of its own right after the group's, the window staying where it was; the group's only terminal takes the group's pane for its own. pane_attach puts it back.";
    const HINTS: Hints = Hints::IDEMPOTENT;
    type Input = PaneDetachInput;
    type Output = PanePlace;

    fn summary(output: &PanePlace) -> String {
        format!("Detached {}", output.summary())
    }
}

/// `pane_attach`: a terminal of its own back in its worktree's terminal group.
#[derive(Debug)]
pub struct PaneAttach;

impl Operation for PaneAttach {
    const NAME: &'static str = "pane_attach";
    const TITLE: &'static str = "Attach pane";
    const SUBJECT: &'static [&'static str] = &["pane"];
    const SCOPE: Scope = Scope::Navigate;
    const DESCRIPTION: &'static str = "Puts `pane`, a terminal of its own, back in its worktree's terminal group, which shows it, out of its split or with its tab; a worktree with no group has the pane become its group. The window stays where it was. Answers the group's pane and tab. Refuses a pane that isn't a terminal of its own.";
    const HINTS: Hints = Hints::IDEMPOTENT;
    type Input = PaneInput;
    type Output = PanePlace;

    fn summary(output: &PanePlace) -> String {
        format!("Attached into {}", output.summary())
    }
}

/// `pane_close`: take one pane out.
#[derive(Debug)]
pub struct PaneClose;

impl Operation for PaneClose {
    const NAME: &'static str = "pane_close";
    const TITLE: &'static str = "Close pane";
    const SUBJECT: &'static [&'static str] = &["pane"];
    const SCOPE: Scope = Scope::Navigate;
    const ALSO: &'static [Scope] = &[Scope::Destructive];
    const DESCRIPTION: &'static str = "Closes one pane, its split's other side taking the room; the last pane closes its tab. Its terminal keeps running in the daemon while tab_reopen can bring it back, the 25 latest closes, but closing a chat's pane stops the chat, unless another pane shows it. Answers `reopen`, which tab_reopen takes to bring the pane back where it was. Refuses with chat_at_work when it's a chat that's working, unless `discard: true`, which needs the destructive scope and the person's confirmation.";
    const HINTS: Hints = Hints::IDEMPOTENT;
    type Input = CloseInput;
    type Output = Closed;

    fn summary(_: &Closed) -> String {
        "Closed the pane".to_owned()
    }

    fn needs_also(input: &CloseInput) -> bool {
        input.discards()
    }
}
