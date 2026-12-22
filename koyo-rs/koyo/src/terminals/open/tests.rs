//! A terminal's tab comes once its daemon says it opened it, with the handle the daemon gave it
//! and called what the daemon calls it; a pane that waits for a terminal and goes before it's
//! open leaves none running.

use gpui_kit::{Entity, TestAppContext};
use koyo_term::TermClient;
use koyo_term_session::test_host::Host;

use crate::chat::tests::stand_in::until;
use crate::model::{Grouped, TermRef};
use crate::place::{HostId, Seat};
use crate::shell::Shell;
use crate::test_support::{repo, select, shell_with, term};

/// A window on one checkout, selected, whose terminals are this machine's, kept by `daemon`.
fn on_daemon(name: &str, daemon: &Host, cx: &mut TestAppContext) -> Entity<Shell> {
    let root = repo(name, &[("README.md", "hi\n")]);
    let (_, shell) = shell_with(&[&root], cx);
    select(&shell, &root, cx);
    let client = TermClient::over(daemon.connector(), "1.0.0");
    shell.update(cx, |shell, cx| {
        shell.shared.update(cx, |shared, _| {
            shared.terminals.of_mut(HostId::This).client = Some(client);
        });
    });
    shell
}

/// Every terminal the panes hold, with what its pane or its group calls it.
fn held(shell: &Entity<Shell>, cx: &TestAppContext) -> Vec<(TermRef, String)> {
    shell.read_with(cx, |shell, cx| {
        let workspace = &shell.shared.read(cx).workspace;
        let unit = workspace.branch(shell.win).expect("a checkout selected");
        (unit.tabs().iter().flat_map(|tab| tab.panes()))
            .flat_map(|pane| match pane.terminal_group() {
                Some(group) => (group.terminals().iter())
                    .map(|grouped| (grouped.terminal.clone(), grouped.title.to_string()))
                    .collect::<Vec<_>>(),
                None => (pane.terminals())
                    .map(|terminal| (terminal.clone(), pane.title.to_string()))
                    .collect(),
            })
            .collect()
    })
}

#[gpui_kit::test]
fn a_terminals_tab_comes_once_its_daemon_opened_it_called_what_the_daemon_calls_it(
    cx: &mut TestAppContext,
) {
    let (daemon, _) = Host::new("");
    let shell = on_daemon("open-then-tab", &daemon, cx);
    shell.update(cx, Shell::new_terminal);
    assert_eq!(held(&shell, cx), [], "no tab while its daemon hasn't opened it");

    until(cx, "its tab", |cx| !held(&shell, cx).is_empty());
    let opened = daemon.opened();
    assert_eq!(opened.len(), 1, "one terminal opened");
    let terminal = TermRef {
        host: HostId::This,
        handle: opened[0].clone(),
    };
    assert_eq!(
        held(&shell, cx),
        [(terminal, "zsh".to_owned())],
        "known by the handle its daemon gave it, and called what the daemon calls it"
    );
}

#[gpui_kit::test]
fn a_pane_closed_while_its_new_terminal_opens_leaves_none_running(cx: &mut TestAppContext) {
    let (daemon, _) = Host::new("");
    let shell = on_daemon("close-while-opening", &daemon, cx);
    let was = term("term_ended");
    shell.update(cx, |shell, cx| {
        let by = shell.win;
        shell.shared.update(cx, |shared, cx| {
            let seat: Seat = shared.workspace.branch(by).unwrap().seat();
            let grouped = Grouped {
                terminal: was.clone(),
                title: "zsh".into(),
            };
            shared.workspace.add_terminal(&seat, grouped, true);
            shared.terminals.renewing.insert(was.clone());
            shared.renew_terminals(vec![was.clone()], cx);
            shared.workspace.let_go_terminal(&was);
            cx.notify();
        });
    });
    assert_eq!(held(&shell, cx), [], "its tab closed while its new shell opened");

    until(cx, "the new shell opened", |_| !daemon.opened().is_empty());
    until(cx, "the new shell closed", |_| daemon.terminals().is_empty());
    assert_eq!(daemon.opened().len(), 1, "opened once");
    assert_eq!(held(&shell, cx), [], "and no tab came for it");
}
