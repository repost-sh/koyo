//! A worktree's Editor as the wire says it: where it stands, and what it's asked to show.

use koyo_proto::workspace::v1 as pb;
use pb::editor_down::Reason;
use pb::follow_editor_response::State;
use pb::show_in_editor_request::Show;

use super::{Invalid, known, required};
use crate::editor::{EditorDown, EditorShow, EditorState};

impl From<EditorState> for pb::FollowEditorResponse {
    fn from(state: EditorState) -> Self {
        let state = match state {
            EditorState::Starting {
                waits_for_container,
            } => State::Starting(pb::EditorStarting {
                waits_for_container,
            }),
            EditorState::Running { start, secret } => {
                State::Running(pb::EditorRunning { start, secret })
            }
            EditorState::Down(down) => {
                let (reason, detail) = match down {
                    EditorDown::Missing => (Reason::Missing, String::new()),
                    EditorDown::Failed(detail) => (Reason::Failed, detail),
                    EditorDown::Ended => (Reason::Ended, String::new()),
                };
                State::Down(pb::EditorDown {
                    reason: reason.into(),
                    detail,
                })
            }
        };
        pb::FollowEditorResponse { state: Some(state) }
    }
}

impl TryFrom<pb::FollowEditorResponse> for EditorState {
    type Error = Invalid;

    fn try_from(response: pb::FollowEditorResponse) -> Result<Self, Invalid> {
        Ok(match required(response.state, "the Editor's state")? {
            State::Starting(starting) => EditorState::Starting {
                waits_for_container: starting.waits_for_container,
            },
            State::Running(running) => EditorState::Running {
                start: running.start,
                secret: running.secret,
            },
            State::Down(down) => {
                let reason = known(down.reason, "the reason an Editor is down", |number| {
                    Reason::try_from(number).ok().filter(|reason| *reason != Reason::Unspecified)
                })?;
                EditorState::Down(match reason {
                    Reason::Missing | Reason::Unspecified => EditorDown::Missing,
                    Reason::Failed => EditorDown::Failed(down.detail),
                    Reason::Ended => EditorDown::Ended,
                })
            }
        })
    }
}

impl From<EditorShow> for Show {
    fn from(show: EditorShow) -> Self {
        match show {
            EditorShow::File { path, line, column } => {
                Show::File(pb::EditorFile { path, line, column })
            }
            EditorShow::Changes => Show::Changes(pb::EditorChanges {}),
        }
    }
}

impl TryFrom<Option<Show>> for EditorShow {
    type Error = Invalid;

    fn try_from(show: Option<Show>) -> Result<Self, Invalid> {
        Ok(match required(show, "what to show")? {
            Show::File(file) => EditorShow::File {
                path: file.path,
                line: file.line,
                column: file.column,
            },
            Show::Changes(pb::EditorChanges {}) => EditorShow::Changes,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_state_of_an_editor_and_every_show_reads_back_as_it_was_written() {
        let states = [
            EditorState::Starting {
                waits_for_container: true,
            },
            EditorState::Running {
                start: 3,
                secret: "5ec2e7".into(),
            },
            EditorState::Down(EditorDown::Missing),
            EditorState::Down(EditorDown::Failed("it broke".into())),
            EditorState::Down(EditorDown::Ended),
        ];
        for state in states {
            let written = pb::FollowEditorResponse::from(state.clone());
            assert_eq!(EditorState::try_from(written), Ok(state));
        }
        let shows = [
            EditorShow::File {
                path: "/var/lib/koyo/work/app/src/main.rs".into(),
                line: Some(12),
                column: None,
            },
            EditorShow::Changes,
        ];
        for show in shows {
            assert_eq!(EditorShow::try_from(Some(Show::from(show.clone()))), Ok(show));
        }
        assert!(EditorShow::try_from(None).is_err());
    }
}
