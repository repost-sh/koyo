//! The Environment panel's words (`docs/cloud.md` 6.3): what it says in each of its six states,
//! which worktree has it, and what **Send to Agent** says.

use koyo_agent::protocol::ids::ThreadId;
use koyo_git::Head;
use koyo_workspace_control::{
    ContainerState, Environment, KoyoScripts, Read, Save, SaveStep, Written,
};

use super::{Agent, Offer, Said, said, sets_up, to_agent};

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
            sentence,
            step,
            output,
            offer,
        } = said(environment, Some(&agent(working)), "monorepo");
        let output = output.map(str::to_owned);
        (written.is_some(), sentence, step, output, offer)
    };
    let sentence = |said: &str| Some(said.to_owned());

    let nothing = environment(None, Save::Unsaved);
    let unwritten = sentence("No environment yet. The agent is working.");
    assert_eq!(says(&nothing, false), (false, unwritten, None, None, None), "nothing written yet");

    let unsaved = environment(Some(shown.clone()), Save::Unsaved);
    let working = sentence("The agent is working.");
    assert_eq!(says(&unsaved, true), (true, working, None, None, None), "the agent at work");
    let done = (true, None, None, None, Some(Offer::Save));
    assert_eq!(says(&unsaved, false), done, "the agent done");

    let install = SaveStep::Install;
    let saving = environment(Some(shown.clone()), Save::Saving { step: install });
    let scratch = sentence("Making the environment from scratch…");
    let step = sentence("Installing dependencies…");
    assert_eq!(says(&saving, false), (true, scratch, step, None, None), "being saved");

    let saved = environment(Some(shown.clone()), Save::Saved);
    let merge = sentence("Saved on koyo/environment. Merge it to use it everywhere.");
    assert_eq!(says(&saved, false), (true, merge, None, None, None), "saved");

    let output = "ERR_PNPM_NO_LOCKFILE".to_owned();
    let detail = "install exited with 1".to_owned();
    let failed = Save::Failed {
        step: install,
        detail,
        output: output.clone(),
    };
    let failed = environment(Some(shown), failed);
    let why = sentence("Couldn't make the environment: install failed.");
    let send = Some(Offer::SendToAgent);
    assert_eq!(says(&failed, false), (true, why, None, Some(output), send), "the save failed");
    assert_eq!(Offer::Save.label(), "Save");
    assert_eq!(Offer::SendToAgent.label(), "Send to Agent");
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
