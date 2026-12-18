//! What the setup's chat can choose from, asked of the server's agent host with the folder's
//! commands, which runs Claude in the worktree, only once its container runs, as the chat is told
//! what to do then: while it's made, Claude has nowhere to run there.

use gpui_kit::TestAppContext;
use koyo_agent::ids::ThreadId;
use koyo_workspace_control::ContainerState;
use serde_json::Value;

use super::{MADE, Rig, started, until};

/// What the agent host was asked of what a chat can choose from, with the folder's commands.
fn asked_in_the_folder(rig: &Rig) -> Vec<Value> {
    let asked = rig.agent.of("GetCatalog").into_iter();
    asked.filter(|params| params["commands"] != false).collect()
}

#[gpui_kit::test]
fn the_setups_chat_asks_what_it_can_choose_from_once_its_container_runs(
    cx: &mut TestAppContext,
) {
    let rig = started("set-up-environment-catalog", true, cx);
    let (shell, host, thread) = (rig.shell.clone(), rig.seat().host, ThreadId(MADE.into()));
    let shown = |cx: &mut TestAppContext| {
        shell.read_with(cx, |shell, cx| {
            let shared = shell.shared.read(cx);
            let pane = shared.workspace.find_chat_pane(host, &thread);
            pane.is_some_and(|(_, pane)| shared.chat_tabs.view(pane).is_some())
        })
    };
    until(cx, "its chat shown", shown);
    cx.run_until_parked();
    assert_eq!(asked_in_the_folder(&rig), Vec::<Value>::new(), "nothing while it's made");

    rig.container(ContainerState::Running);
    until(cx, "asked once it runs", |_| !asked_in_the_folder(&rig).is_empty());
    let asked = asked_in_the_folder(&rig).remove(0);
    assert_eq!(asked["cwd"], rig.made.display().to_string());
}
