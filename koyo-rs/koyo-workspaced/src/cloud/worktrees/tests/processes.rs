//! A worktree's processes (`docs/cloud.md` 3.5): each run by the host's terminal daemon, as Koyo
//! asks it, in a terminal of its own in the worktree, named after it, once `start` has run, as
//! the container is made and each time it starts again; and a start whose processes no terminal
//! daemon is there to run failing, saying so, until it's tried again with one there.

use koyo_term_control::{ClientKind, Naming, OpenRequest, Place, Program, Selector};

use super::stubs::terminal_daemon;
use super::*;

/// The container of the worktree `fix-login`.
const NAME: &str = "monorepo-fix-login";

/// A server whose project's `.koyo/koyo.yml` names the processes `web` and `api`.
fn with_processes(test: &str) -> Server {
    let server = Server::new(test);
    let yml = server.mac.join(".koyo/koyo.yml");
    let mut koyo_yml = fs::read_to_string(&yml).unwrap();
    koyo_yml.push_str("processes:\n  web: pnpm dev\n  api: pnpm api\n");
    fs::write(&yml, koyo_yml).unwrap();
    git(&server.mac, &["commit", "--quiet", "-am", "the project's processes"]);
    server
}

/// What Koyo asks the terminal daemon to open for the processes of the worktree whose checkout
/// is `checkout`, as Koyo: each by its name, its command a line, run again where it ended.
fn opens(checkout: &Path) -> Vec<(ClientKind, OpenRequest)> {
    let open = |name: &str, command: &str| {
        let place = Place::worktree(Selector::Path(checkout.to_owned()));
        let program = Program::Line(command.to_owned());
        let request = OpenRequest {
            respawn: true,
            ..OpenRequest::new(place, Naming::Exactly(name.to_owned()), program)
        };
        (ClientKind::Koyo, request)
    };
    vec![open("api", "pnpm api"), open("web", "pnpm dev")]
}

#[test]
fn each_process_runs_in_a_terminal_of_its_own_after_start_and_again_as_its_container_starts() {
    let server = with_processes("cloud-processes");
    let opened = terminal_daemon(&server.root.join("t.sock"));
    let (project, made) = server.create_from_mac("fix-login", from_main(), &[]).unwrap();
    let made = server.until(&project, &made, running);
    let checkout = server.checkout(NAME);
    assert_eq!(*opened.lock(), opens(&checkout));

    server.client.restart_container(&project, &made.id).unwrap();
    server.until(&project, &made, working(ContainerStep::Start));
    server.until(&project, &made, running);
    assert_eq!(*opened.lock(), [opens(&checkout), opens(&checkout)].concat());
}

#[test]
fn with_no_terminal_daemon_the_start_fails_saying_so_and_runs_them_once_tried_again() {
    let server = with_processes("cloud-processes-later");
    let (project, made) = server.create_from_mac("fix-login", from_main(), &[]).unwrap();
    let failed = server.until(&project, &made, |worktree| {
        matches!(worktree.container, Some(ContainerState::Failed { .. }))
    });
    let detail = "the terminals aren't running".to_owned();
    let step = ContainerStep::Start;
    assert_eq!(failed.container, Some(ContainerState::Failed { step, detail }));
    let checkout = server.checkout(NAME);
    assert_eq!(fs::read_to_string(checkout.join("started")).unwrap(), "services\nstarted\n");

    let opened = terminal_daemon(&server.root.join("t.sock"));
    server.client.try_container_again(&project, &made.id).unwrap();
    server.until(&project, &made, running);
    assert_eq!(*opened.lock(), opens(&checkout));
}
