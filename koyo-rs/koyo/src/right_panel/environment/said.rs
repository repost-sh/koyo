//! What the Environment panel says of an environment (`docs/cloud.md` 6.3), in each of its
//! states: its setup under way; what's written, section by section (`shown`); a save's steps, a
//! line each, how the one under way goes beside it and how much of it is done under it; what's
//! saved, or what failed and its output; and what it offers to do.

use koyo_workspace_control::{Count, Environment, Save, SaveFailure, SaveStep};

use super::Setup;
use super::shown::{Shown, shown};
use crate::checklist::{Line, Mark};

/// What the panel offers to do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Offer {
    Save,
    SendToAgent,
}

impl Offer {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Offer::Save => "Save",
            Offer::SendToAgent => "Send to Agent",
        }
    }
}

/// What the panel says of an environment (6.3).
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Said<'a> {
    /// How the setup stands while it's under way, said first, beside a spinner, as its worktree's
    /// row says it ([`Setting::sentence`]): "Making monorepo's container", "Setting up monorepo's
    /// environment".
    pub working: Option<String>,
    /// What's written, each section as soon as it's known.
    pub written: Shown<'a>,
    /// A save under way, or one that failed: each step it took checked, a line each, then the
    /// one it's at beside a spinner, "Installing", or the one that failed beside an X and what
    /// failed under it, "Couldn't make the environment: install failed.", as the sheet says why
    /// a server isn't ready.
    pub checklist: Vec<Line>,
    /// How much of the step under way is done, as its tool counts it, drawn as a bar under it.
    pub count: Option<Count>,
    /// How it stands otherwise: "Saved on koyo/environment. …".
    pub sentence: Option<String>,
    /// What the part of the project's a save failed at printed last, when it printed anything.
    pub output: Option<&'a str>,
    pub offer: Option<Offer>,
}

/// What the panel says of `environment` in the project called `project` at `now`, in seconds
/// since 1970, its `setup` as the window knows it: its container being made, or its agent at
/// work, and what's known so far; what's written, and **Save** once there's a `.koyo/koyo.yml` to
/// save; being saved, its steps done and the one under way, how long that's taken and what's
/// left beside it, and how much of it is done under it where that's counted; saved; or those
/// steps, the one that failed marked so, and what failed: Koyo's own work, why, alone; or the
/// project's, its output when it printed any, to send to the agent, which can mend it.
pub(crate) fn said<'a>(
    environment: &'a Environment,
    setup: &Setup,
    project: &str,
    now: u64,
) -> Said<'a> {
    let said = Said {
        working: None,
        written: shown(&environment.written, project),
        checklist: Vec::new(),
        count: None,
        sentence: None,
        output: None,
        offer: None,
    };
    match &environment.save {
        Save::Saving { done, step, pace } => {
            let at = Line::marked(Mark::Working, step.working()).beside(pace.sentence(now));
            Said {
                checklist: saving(done, at),
                count: pace.count,
                ..said
            }
        }
        Save::Failed { done, step, failure } => {
            let mut checklist = saving(done, Line::marked(Mark::Failed, step.working()));
            checklist.extend(environment.save.sentence().map(Line::said));
            let (output, offer) = match failure {
                SaveFailure::Koyo { .. } => (None, None),
                SaveFailure::Project { output, .. } => {
                    let printed = (!output.is_empty()).then_some(output.as_str());
                    (printed, setup.agent.as_ref().map(|_| Offer::SendToAgent))
                }
            };
            Said {
                checklist,
                output,
                offer,
                ..said
            }
        }
        Save::Saved => Said {
            sentence: environment.save.sentence(),
            ..said
        },
        Save::Unsaved => match setup.setting() {
            Some(setting) => Said {
                working: Some(setting.sentence(project)),
                ..said
            },
            None => Said {
                offer: environment.written.tree.as_ref().map(|_| Offer::Save),
                ..said
            },
        },
    }
}

/// A save's steps, a line each: those it took, `done`, checked, then `at`, the one it's at or
/// failed at.
fn saving(done: &[SaveStep], at: Line) -> Vec<Line> {
    let done = done.iter().map(|done| Line::marked(Mark::Done, done.working()));
    done.chain([at]).collect()
}

/// What **Send to Agent** says to the agent of a save that failed as `detail` says, after
/// printing `output`: "Saving the environment failed: install exited with 1." and the output,
/// fenced as it printed it.
pub(crate) fn to_agent(detail: &str, output: &str) -> String {
    let longest = (output.split(|c| c != '`')).map(str::len).max().unwrap_or(0);
    let fence = "`".repeat(longest.max(2) + 1);
    format!("Saving the environment failed: {detail}.\n\n{fence}\n{output}\n{fence}")
}
