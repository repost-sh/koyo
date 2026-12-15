//! A Cloud worktree's Editor, started in its container through Incus (slice 5): its settings,
//! and the folders they're in, written there as `koyo`'s, the server run at the worktree with the
//! link's socket, and a browser's way to it the device Incus listens with on the server, which
//! the test stands in for with a link to the server's socket in the container.

use std::os::unix::fs::{PermissionsExt as _, symlink};

use koyo_place::testing::ran;
use koyo_workspace_control::EditorState;

use super::*;

#[test]
fn a_cloud_worktree_s_editor_starts_in_its_container_its_settings_written_there() {
    let server = Server::with_editor("cloud-editor", Some(crate::editor::tests::NODE));
    let name = "monorepo-fix-login";
    let (project, made) = server.create_from_mac("fix-login", from_main(), &[]).unwrap();
    server.until(&project, &made, running);
    let inside = Path::new(&server.layout.home).join(".koyo/editor");
    let here = server.data.join("editor").join(&made.id.0);
    symlink(inside.join("server.sock"), here.join("server.sock")).unwrap();

    let (states, _following) = server.client.follow_editor(&project, &made.id).unwrap();
    let deadline = Instant::now() + WAIT;
    let mut state = states.recv_deadline(deadline).unwrap();
    while matches!(state, EditorState::Starting { .. }) {
        state = states.recv_deadline(deadline).unwrap();
    }
    assert!(matches!(state, EditorState::Running { .. }), "{state:?}");

    let settings = fs::read_to_string(inside.join("user/User/settings.json")).unwrap();
    assert_eq!(settings, koyo_daemon::editor::settings());
    let modes = [
        ("user", 0o700),
        ("user/User", 0o700),
        ("user/User/settings.json", 0o600),
        ("config.yaml", 0o600),
    ];
    for (path, mode) in modes {
        let written = fs::metadata(inside.join(path)).unwrap().permissions().mode() & 0o777;
        assert_eq!(written, mode, "{path}");
    }
    let config = inside.join("config.yaml").display().to_string();
    let started = (ran(&server.standin).into_iter())
        .find(|exec| exec.program.last() == Some(&config))
        .unwrap();
    let node = server.root.join("editor-server/lib/node").display().to_string();
    assert_eq!(started.program.first(), Some(&node), "{:?}", started.program);
    assert_eq!((started.exec.instance.as_str(), started.exec.user), (name, 1000));
    assert_eq!(started.exec.cwd, server.checkout(name).display().to_string());
    let link = inside.join("link.sock").display().to_string();
    assert_eq!(started.environment.get("KOYO_EDITOR_LINK"), Some(&link));
}
