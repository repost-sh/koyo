//! A worktree's tabs and their panes (`tabs.proto`): opening, moving and closing them; what's
//! listed of them (`listing`); a new pane (`pane`).

mod listing;
mod pane;

use koyo_proto::app::v1 as pb;
use koyo_rpc::call::{Invalid, required};
use koyo_rpc::said_as;

use crate::convert::{chosen, enumerated, enumeration, given, number};
use crate::ops::file::{ChangesOpenInput, FileOpenInput};
use crate::ops::pane::{PaneInput, PaneResizeInput, PaneResizeOutput, PaneSplitInput};
use crate::ops::shared::{Closed, Edge, PanePlace, PaneSpec};
use crate::ops::tab::{
    CloseInput, Place, TabMoveInput, TabOpenInput, TabReopenInput, TabSelectInput,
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
    FocusPaneResponse,
    DetachPaneResponse,
    OpenFileResponse,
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
            select: value.select,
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
            name: spec.name,
            command: spec.command,
            chat: spec.chat,
            place: chosen::<pb::Placing, _>(value.placing, "where the tab goes")?,
            select: value.select,
        })
    }
}

impl TryFrom<TabSelectInput> for pb::SelectTabRequest {
    type Error = Invalid;

    fn try_from(value: TabSelectInput) -> Result<Self, Invalid> {
        use pb::select_tab_request::Tab;
        let tab = match (value.pane, value.index) {
            (Some(pane), None) if value.worktree.is_none() => Tab::Pane(pane),
            (None, Some(index)) => Tab::At(pb::TabAt {
                worktree: value.worktree.unwrap_or_default(),
                index,
            }),
            _ => {
                return Err(Invalid(
                    "give `pane`, or `index` with its `worktree`".to_owned(),
                ));
            }
        };
        Ok(pb::SelectTabRequest { tab: Some(tab) })
    }
}

impl TryFrom<pb::SelectTabRequest> for TabSelectInput {
    type Error = Invalid;

    fn try_from(value: pb::SelectTabRequest) -> Result<Self, Invalid> {
        use pb::select_tab_request::Tab;
        Ok(match required(value.tab, "which tab")? {
            Tab::Pane(pane) => TabSelectInput {
                pane: Some(pane),
                worktree: None,
                index: None,
            },
            Tab::At(at) => TabSelectInput {
                pane: None,
                worktree: given(at.worktree),
                index: Some(at.index),
            },
        })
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
        use crate::ops::pane::SplitSource;
        use pb::split_pane_request::With;
        let with = match value.source().map_err(|error| Invalid(error.message))? {
            SplitSource::Move(pane) => With::Move(pane),
            SplitSource::New(spec) => With::New(spec.try_into()?),
        };
        Ok(pb::SplitPaneRequest {
            pane: value.pane,
            edge: i32::from(pb::Edge::from(value.edge)),
            with: Some(with),
            select: value.select,
        })
    }
}

impl TryFrom<pb::SplitPaneRequest> for PaneSplitInput {
    type Error = Invalid;

    fn try_from(value: pb::SplitPaneRequest) -> Result<Self, Invalid> {
        use pb::split_pane_request::With;
        let mut input = PaneSplitInput {
            pane: value.pane,
            edge: enumerated::<pb::Edge, _>(value.edge, "the edge")?,
            move_pane: None,
            kind: None,
            url: None,
            viewport: None,
            file: None,
            line: None,
            column: None,
            terminal: None,
            name: None,
            command: None,
            chat: None,
            select: value.select,
        };
        match required(value.with, "what goes beside it")? {
            With::Move(pane) => input.move_pane = Some(pane),
            With::New(pane) => {
                let spec = PaneSpec::try_from(pane)?;
                input.kind = Some(spec.kind);
                input.url = spec.url;
                input.viewport = spec.viewport;
                input.file = spec.file;
                input.line = spec.line;
                input.column = spec.column;
                input.terminal = spec.terminal;
                input.name = spec.name;
                input.command = spec.command;
                input.chat = spec.chat;
            }
        }
        Ok(input)
    }
}

said_as!(PaneInput { pane } in FocusPaneRequest, DetachPaneRequest);

impl TryFrom<PaneResizeInput> for pb::ResizePaneRequest {
    type Error = Invalid;

    fn try_from(value: PaneResizeInput) -> Result<Self, Invalid> {
        Ok(pb::ResizePaneRequest {
            pane: value.pane,
            ratio: value.ratio,
        })
    }
}

impl TryFrom<pb::ResizePaneRequest> for PaneResizeInput {
    type Error = Invalid;

    fn try_from(value: pb::ResizePaneRequest) -> Result<Self, Invalid> {
        Ok(PaneResizeInput {
            pane: value.pane,
            ratio: value.ratio,
        })
    }
}

impl From<PaneResizeOutput> for pb::ResizePaneResponse {
    fn from(value: PaneResizeOutput) -> Self {
        pb::ResizePaneResponse { ratio: value.ratio }
    }
}

impl TryFrom<pb::ResizePaneResponse> for PaneResizeOutput {
    type Error = Invalid;

    fn try_from(value: pb::ResizePaneResponse) -> Result<Self, Invalid> {
        Ok(PaneResizeOutput { ratio: value.ratio })
    }
}

impl TryFrom<FileOpenInput> for pb::OpenFileRequest {
    type Error = Invalid;

    fn try_from(value: FileOpenInput) -> Result<Self, Invalid> {
        Ok(pb::OpenFileRequest {
            path: value.path,
            line: value.line.unwrap_or_default(),
            column: value.column.unwrap_or_default(),
            worktree: value.worktree.unwrap_or_default(),
            select: value.select,
        })
    }
}

impl TryFrom<pb::OpenFileRequest> for FileOpenInput {
    type Error = Invalid;

    fn try_from(value: pb::OpenFileRequest) -> Result<Self, Invalid> {
        Ok(FileOpenInput {
            path: value.path,
            line: given(value.line),
            column: given(value.column),
            worktree: given(value.worktree),
            select: value.select,
        })
    }
}

impl TryFrom<ChangesOpenInput> for pb::OpenChangesRequest {
    type Error = Invalid;

    fn try_from(value: ChangesOpenInput) -> Result<Self, Invalid> {
        Ok(pb::OpenChangesRequest {
            worktree: value.worktree.unwrap_or_default(),
            select: value.select,
        })
    }
}

impl TryFrom<pb::OpenChangesRequest> for ChangesOpenInput {
    type Error = Invalid;

    fn try_from(value: pb::OpenChangesRequest) -> Result<Self, Invalid> {
        Ok(ChangesOpenInput {
            worktree: given(value.worktree),
            select: value.select,
        })
    }
}
