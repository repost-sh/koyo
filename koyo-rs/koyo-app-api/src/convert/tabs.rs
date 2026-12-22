//! A worktree's tabs and their panes (`tabs.proto`): opening, moving and closing them; what's
//! listed of them (`listing`); a new pane (`pane`).

mod listing;
mod pane;

use koyo_proto::app::v1 as pb;
use koyo_rpc::call::{Invalid, required};
use koyo_rpc::said_as;

use crate::convert::{chosen, enumerated, enumeration, given, number};
use crate::ops::file::ChangesOpenInput;
use crate::ops::pane::{PaneDetachInput, PaneInput, PaneSplitInput};
use crate::ops::shared::{Closed, Edge, PanePlace, PaneSpec};
use crate::ops::tab::{
    CloseInput, Place, SplitAt, TabMoveInput, TabOpenInput, TabReopenInput, TabSelectInput,
};

enumeration!(Edge {
    Left,
    Right,
    Top,
    Bottom,
});

enumeration!(Place => Placing {
    End => End,
    Beside => Beside,
});

said_as!(
    PanePlace => place in OpenTabResponse,
    SelectTabResponse,
    MoveTabResponse,
    ReopenResponse,
    SplitPaneResponse,
    DetachPaneResponse,
    AttachPaneResponse,
    OpenChangesResponse,
    OpenChatResponse,
    DuplicatePageResponse,
);

impl TryFrom<TabOpenInput> for pb::OpenTabRequest {
    type Error = Invalid;

    fn try_from(value: TabOpenInput) -> Result<Self, Invalid> {
        Ok(pb::OpenTabRequest {
            pane: Some(value.spec().try_into()?),
            worktree: value.worktree.unwrap_or_default(),
            placing: number::<_, pb::Placing>(value.place),
            split: value.split.map(|split| pb::Beside {
                pane: split.pane,
                edge: i32::from(pb::Edge::from(split.edge)),
            }),
            select: Some(value.select),
        })
    }
}

impl TryFrom<pb::OpenTabRequest> for TabOpenInput {
    type Error = Invalid;

    fn try_from(value: pb::OpenTabRequest) -> Result<Self, Invalid> {
        let spec = PaneSpec::try_from(required(value.pane, "what the tab shows")?)?;
        Ok(TabOpenInput {
            worktree: given(value.worktree),
            kind: spec.kind,
            url: spec.url,
            viewport: spec.viewport,
            file: spec.file,
            line: spec.line,
            column: spec.column,
            terminal: spec.terminal,
            chat: spec.chat,
            place: chosen::<pb::Placing, _>(value.placing, "where the tab goes")?,
            split: (value.split)
                .map(|split| {
                    Ok::<_, Invalid>(SplitAt {
                        pane: split.pane,
                        edge: enumerated::<pb::Edge, _>(split.edge, "the edge")?,
                    })
                })
                .transpose()?,
            select: value.select.unwrap_or_default(),
        })
    }
}

impl TryFrom<TabSelectInput> for pb::SelectTabRequest {
    type Error = Invalid;

    fn try_from(value: TabSelectInput) -> Result<Self, Invalid> {
        Ok(pb::SelectTabRequest {
            tab: Some(pb::select_tab_request::Tab::Pane(value.pane)),
        })
    }
}

impl TryFrom<pb::SelectTabRequest> for TabSelectInput {
    type Error = Invalid;

    fn try_from(value: pb::SelectTabRequest) -> Result<Self, Invalid> {
        let pb::select_tab_request::Tab::Pane(pane) = required(value.tab, "which pane")?;
        Ok(TabSelectInput { pane })
    }
}

impl TryFrom<TabMoveInput> for pb::MoveTabRequest {
    type Error = Invalid;

    fn try_from(value: TabMoveInput) -> Result<Self, Invalid> {
        Ok(pb::MoveTabRequest {
            pane: value.pane,
            to: value.to,
        })
    }
}

impl TryFrom<pb::MoveTabRequest> for TabMoveInput {
    type Error = Invalid;

    fn try_from(value: pb::MoveTabRequest) -> Result<Self, Invalid> {
        Ok(TabMoveInput {
            pane: value.pane,
            to: value.to,
        })
    }
}

said_as!(
    CloseInput {
        pane;
        discard: Option::unwrap_or_default, given
    } in CloseTabRequest, ClosePaneRequest
);
said_as!(Closed => closed in CloseTabResponse, ClosePaneResponse);
said_as!(Closed { reopen: Option::unwrap_or_default, given } in Closed);

impl TryFrom<TabReopenInput> for pb::ReopenRequest {
    type Error = Invalid;

    fn try_from(value: TabReopenInput) -> Result<Self, Invalid> {
        Ok(pb::ReopenRequest {
            closed: value.closed.unwrap_or_default(),
        })
    }
}

impl TryFrom<pb::ReopenRequest> for TabReopenInput {
    type Error = Invalid;

    fn try_from(value: pb::ReopenRequest) -> Result<Self, Invalid> {
        Ok(TabReopenInput {
            closed: given(value.closed),
        })
    }
}

impl TryFrom<PaneSplitInput> for pb::SplitPaneRequest {
    type Error = Invalid;

    fn try_from(value: PaneSplitInput) -> Result<Self, Invalid> {
        Ok(pb::SplitPaneRequest {
            pane: value.pane,
            edge: i32::from(pb::Edge::from(value.edge)),
            with: Some(pb::split_pane_request::With::Move(value.move_pane)),
            select: Some(value.select),
        })
    }
}

impl TryFrom<pb::SplitPaneRequest> for PaneSplitInput {
    type Error = Invalid;

    fn try_from(value: pb::SplitPaneRequest) -> Result<Self, Invalid> {
        let pb::split_pane_request::With::Move(move_pane) =
            required(value.with, "which pane goes beside it")?;
        Ok(PaneSplitInput {
            pane: value.pane,
            edge: enumerated::<pb::Edge, _>(value.edge, "the edge")?,
            move_pane,
            select: value.select.unwrap_or_default(),
        })
    }
}

said_as!(PaneInput { pane } in AttachPaneRequest);
said_as!(PaneDetachInput { pane; terminal: Option::unwrap_or_default, given } in DetachPaneRequest);

impl TryFrom<ChangesOpenInput> for pb::OpenChangesRequest {
    type Error = Invalid;

    fn try_from(value: ChangesOpenInput) -> Result<Self, Invalid> {
        Ok(pb::OpenChangesRequest {
            worktree: value.worktree.unwrap_or_default(),
            select: Some(value.select),
        })
    }
}

impl TryFrom<pb::OpenChangesRequest> for ChangesOpenInput {
    type Error = Invalid;

    fn try_from(value: pb::OpenChangesRequest) -> Result<Self, Invalid> {
        Ok(ChangesOpenInput {
            worktree: given(value.worktree),
            select: value.select.unwrap_or_default(),
        })
    }
}
