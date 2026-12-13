//! Where terminals run, a held worktree's and those of no worktree, wherever their programs say
//! their folders moved.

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
    let terminal = person.open(&waiting("in-plain", opened)).unwrap();
    assert_eq!(terminal.cwd, server.web);
    let held = held(&server, ClientKind::Relay);
    let web = format!("--cwd {} --", server.web.display());
    for (name, moved) in [("to-root", PathBuf::from("/")), ("to-api", server.api.clone())] {
        let says = format!("printf '\\033]7;file://h{}\\007'", moved.display());
        let request = OpenRequest::new(of(Selector::Current), Naming::Exactly(name.into()), Program::Line(says));
        let terminal = held.open(&request).unwrap();
        held.heard_until(&terminal.handle, |kind| matches!(kind, EventKind::Exited { .. }));
        wait_for(|| server.daemon.record(&terminal.handle).unwrap().cwd == moved);
        let before = ran(&server).len();
        let again = OpenRequest {
            program: None,
            respawn: true,
            ..waiting(name, of(Selector::Current))
        };
        held.open(&again).unwrap();
        wait_for(|| ran(&server).len() > before);
        let started = ran(&server).pop().unwrap();
        assert!(started.contains(&web), "{name} started as {started}");
    }
}

/// A terminal of no worktree runs in the place of the folder it was opened in, wherever its
/// program said its folder moved: one opened in a container's folder runs again in that
/// container, at that folder, never on the server; one opened in a folder of the server's runs
/// again here, never in a container.
#[test]
fn a_terminal_of_no_worktree_runs_where_it_was_opened_wherever_its_folder_moved() {
    let server = server("termd-none-moved");
    let person = person(&server);
    let cases = [
        ("in-web", server.web.join("src"), PathBuf::from("/"), true),
        ("in-plain", server.plain.clone(), server.web.clone(), false),
    ];
    for (name, opened, moved, contained) in cases {
        let says = format!("printf '\\033]7;file://h{}\\007'", moved.display());
        let place = Place::NoWorktree { cwd: opened.clone() };
        let says = Program::argv(vec!["/bin/sh".into(), "-c".into(), says]);
        let request = OpenRequest::new(place.clone(), Naming::Exactly(name.into()), says);
        let terminal = person.open(&request).unwrap();
        let ended = |incarnation: u32| {
            let record = server.daemon.record(&terminal.handle).unwrap();
            record.incarnation == incarnation && record.exit.is_some()
        };
        wait_for(|| ended(1) && server.daemon.record(&terminal.handle).unwrap().cwd == moved);
        let before = ran(&server).len();
        let again = OpenRequest {
            program: None,
            respawn: true,
            ..OpenRequest::new(place, Naming::Exactly(name.into()), Program::Shell)
        };
        person.open(&again).unwrap();
        wait_for(|| ended(2));
        let started = ran(&server);
        if contained {
            assert_eq!(started.len(), before + 1, "{name} ran again outside its container");
            let at = format!("--cwd {} --", opened.display());
            assert!(started[before].contains(&at), "{name} started as {}", started[before]);
        } else {
            let contained = &started[before..];
            assert_eq!(contained.len(), 0, "{name} ran again in a container: {contained:?}");
        }
    }
}

/// How the server's `koyo` was started, each time.
pub(super) fn ran(server: &Server) -> Vec<String> {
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
