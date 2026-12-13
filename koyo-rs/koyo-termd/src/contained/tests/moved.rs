//! Where a held worktree's terminals run, wherever their programs say their folders moved.

use super::*;

/// A terminal of a container's worktree runs in that container wherever its folder is said to
/// be: opened in a folder of the server's, or run again after its program said its folder moved
/// to the server's root or into another container, it starts at its worktree's root, through
/// `koyo container exec`, never here and never in another container.
#[test]
fn a_containers_terminal_runs_in_its_container_wherever_its_folder_moved() {
    let server = server("termd-held-moved");
    let person = person(&server);
    let opened = Place::Worktree {
        selector: Selector::Path(server.web.clone()),
        cwd: Some(server.plain.clone()),
    };
    let terminal = person.open(waiting("in-plain", opened)).unwrap();
    assert_eq!(terminal.cwd, server.web);
    let held = held(&server, ClientKind::Relay);
    let web = format!("--cwd {} --", server.web.display());
    for (name, moved) in [("to-root", PathBuf::from("/")), ("to-api", server.api.clone())] {
        let says = format!("printf '\\033]7;file://h{}\\007'", moved.display());
        let request = OpenRequest::new(of(Selector::Current), Naming::Exactly(name.into()), Program::Line(says));
        let terminal = held.open(request).unwrap();
        held.heard_until(&terminal.handle, |kind| matches!(kind, EventKind::Exited { .. }));
        assert_eq!(server.daemon.record(&terminal.handle).unwrap().cwd, moved);
        let before = ran(&server).len();
        let again = OpenRequest {
            program: None,
            respawn: true,
            ..waiting(name, of(Selector::Current))
        };
        held.open(again).unwrap();
        wait_for(|| ran(&server).len() > before);
        let started = ran(&server).pop().unwrap();
        assert!(started.contains(&web), "{name} started as {started}");
    }
}

/// How the server's `koyo` was started, each time.
fn ran(server: &Server) -> Vec<String> {
    let ran = fs::read_to_string(&server.ran).unwrap_or_default();
    ran.lines().map(str::to_owned).collect()
}

pub(super) fn wait_for(mut condition: impl FnMut() -> bool) {
    let deadline = Instant::now() + WAIT;
    while !condition() {
        assert!(Instant::now() < deadline, "not within {WAIT:?}");
        std::thread::park_timeout(std::time::Duration::from_millis(20));
    }
}

/// A held client attached to a terminal of its worktree that is run again as a chat's, as the
/// app runs a chat's terminal again by its name, is detached from it first, and sees no more of
/// it.
#[test]
fn a_terminal_run_again_as_a_chats_is_no_more_a_held_clients() {
    let server = server("termd-held-squat");
    let held = held(&server, ClientKind::Relay);
    let terminal = held.open(waiting("squat", of(Selector::Current))).unwrap();
    let attach = RequestBody::Attach {
        handle: terminal.handle.clone(),
        size: Some(Size::cells(60, 12)),
        mode: AttachMode::Observe,
        since_offset: None,
    };
    held.ask(attach).unwrap();
    assert_eq!(server.daemon.record(&terminal.handle).unwrap().attached_clients, 1);
    let person = person(&server);
    let kill = RequestBody::Signal {
        handle: terminal.handle.clone(),
        signal: Signal::Kill,
    };
    person.ask(kill).unwrap();
    person.heard_until(&terminal.handle, |kind| matches!(kind, EventKind::Exited { .. }));
    let chat = Program::Chat(koyo_term_control::CliChat {
        provider: "claude".into(),
        id: "0b5e6f0a-6a3c-4c58-9d0e-0d3a3f0f7a11".into(),
    });
    let again = OpenRequest {
        respawn: true,
        ..OpenRequest::new(of(Selector::Path(server.web.clone())), Naming::Exactly("squat".into()), chat)
    };
    let chats = person.open(again).unwrap();
    assert_eq!((chats.handle, chats.attached_clients), (terminal.handle, 0));
    assert!(held.list().is_empty());
}
