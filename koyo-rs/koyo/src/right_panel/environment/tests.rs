//! The Environment panel's words (`docs/cloud.md` 6.3): what it says in each of its six states,
//! which worktree has it, and what **Send to Agent** says.

use koyo_agent::protocol::ids::ThreadId;
use koyo_git::Head;
use koyo_workspace_control::{
    ContainerState, Environment, KoyoScripts, Read, Save, SaveStep, Written,
};

use super::{Agent, Offer, Said, said, sets_up, to_agent};
use crate::checklist::{Line, Mark};

fn written() -> Written {
    Written {
        tree: "4b825dc6".into(),
        scripts: Read::Read(KoyoScripts {
            install: Some("pnpm install --frozen-lockfile".into()),
            start: Some("pnpm db:up".into()),
        }),
        packages: Read::Read(vec!["nodejs_22".into(), "pnpm".into()]),
    }
}

fn agent(working: bool) -> Agent {
    Agent {
        thread: ThreadId("setup".into()),
        working,
    }
}

#[test]
fn each_state_says_what_the_panel_says() {
    let shown = written();
    let environment = |written: Option<Written>, save| Environment { written, save };
    let says = |environment: &Environment, working| {
        let Said {
            written,
            checklist,
            sentence,
            output,
            offer,
        } = said(environment, Some(&agent(working)), "monorepo");
        let output = output.map(str::to_owned);
        (written.is_some(), checklist, sentence, output, offer)
    };
    let sentence = |said: &str| Some(said.to_owned());
    let none = Vec::new;

    let nothing = environment(None, Save::Unsaved);
    let unwritten = sentence("No environment yet. The agent is working.");
    let unwritten = (false, none(), unwritten, None, None);
    assert_eq!(says(&nothing, false), unwritten, "nothing written yet");

    let unsaved = environment(Some(shown.clone()), Save::Unsaved);
    let working = sentence("The agent is working.");
    assert_eq!(says(&unsaved, true), (true, none(), working, None, None), "the agent at work");
    let done = (true, none(), None, None, Some(Offer::Save));
    assert_eq!(says(&unsaved, false), done, "the agent done");

    let saved = environment(Some(shown), Save::Saved);
    let merge = sentence("Saved on koyo/environment. Merge it to use it everywhere.");
    assert_eq!(says(&saved, false), (true, none(), merge, None, None), "saved");
    assert_eq!(Offer::Save.label(), "Save");
    assert_eq!(Offer::SendToAgent.label(), "Send to Agent");
}

/// A line of the save's checklist, marked as `mark` says; a step of the save's when `step`.
fn line(mark: Mark, words: &str, step: bool) -> Line {
    Line {
        step,
        ..Line::marked(mark, words)
    }
}

#[test]
fn a_save_says_the_steps_it_took_and_the_one_it_s_at_or_failed_at() {
    let environment = |save| Environment {
        written: Some(written()),
        save,
    };
    let says = |save| {
        let environment = environment(save);
        let Said {
            checklist,
            sentence,
            output,
            offer,
            ..
        } = said(&environment, Some(&agent(false)), "monorepo");
        (checklist, sentence, output.map(str::to_owned), offer)
    };
    let made = [SaveStep::Environment, SaveStep::Container];
    let saving = Save::Saving {
        done: made.to_vec(),
        step: SaveStep::Install,
    };
    let lines = vec![
        line(Mark::Working, "Making the environment from scratch", false),
        line(Mark::Done, "Making monorepo's environment", true),
        line(Mark::Done, "Making the container", true),
        line(Mark::Working, "Installing dependencies", true),
    ];
    assert_eq!(says(saving), (lines, None, None, None), "being saved, at install");
    let found = Save::Saving {
        done: Vec::new(),
        step: SaveStep::Container,
    };
    let container = vec![
        line(Mark::Working, "Making the environment from scratch", false),
        line(Mark::Working, "Making the container", true),
    ];
    assert_eq!(says(found).0, container, "an environment the server has isn't said");

    let output = "ERR_PNPM_NO_LOCKFILE".to_owned();
    let failed = Save::Failed {
        done: made.to_vec(),
        step: SaveStep::Install,
        detail: "install exited with 1".to_owned(),
        output: output.clone(),
    };
    let lines = vec![
        line(Mark::Failed, "Making the environment from scratch", false),
        line(Mark::Done, "Making monorepo's environment", true),
        line(Mark::Done, "Making the container", true),
        line(Mark::Failed, "Installing dependencies", true),
        Line::said("Couldn't make the environment: install failed."),
    ];
    let send = Some(Offer::SendToAgent);
    assert_eq!(says(failed), (lines, None, Some(output), send), "the save failed at install");
}

#[test]
fn send_to_agent_says_what_failed_and_the_output_as_it_printed_it() {
    assert_eq!(
        to_agent("install exited with 1", "npm ERR! missing: pg@8"),
        "Saving the environment failed: install exited with 1.\n\n```\nnpm ERR! missing: pg@8\n```"
    );
    assert_eq!(
        to_agent("start exited with 2", "see ```this```"),
        "Saving the environment failed: start exited with 2.\n\n````\nsee ```this```\n````",
        "fenced longer than any run of backticks in it"
    );
}

#[test]
fn a_worktree_in_cloud_on_koyo_environment_has_the_panel() {
    let running = Some(&ContainerState::Running);
    let on = |branch: &str| Head::Branch(branch.to_owned());
    assert!(sets_up(running, &on("koyo/environment")));
    assert!(!sets_up(running, &on("fix-login")), "another worktree in Cloud");
    assert!(!sets_up(None, &on("koyo/environment")), "a folder on that branch");
}
