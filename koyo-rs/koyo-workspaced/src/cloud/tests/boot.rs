//! The preparation after the server's boot (`docs/cloud.md` 3.1): the service starts while Incus
//! still starts the containers it starts then, one by one, each busy starting, and the
//! preparation waits for Incus to say it's ready before it changes what they use: the profile
//! `koyo` among it, which follows the kernel's memory, which the boot's new kernel moved.

use std::thread;

use super::*;

/// The worktree's container the server's boot starts.
const STARTED: &str = "monorepo-fix-login";

/// Here Incus holds its start until the preparation has asked twice whether it's ready, which
/// one that goes on at the first answer never does, and refuses meanwhile a change to the
/// profile the container it starts uses, as Incus 6.0.4 does: the preparation that changed it
/// then failed, and the container's start sequence never ran.
#[test]
fn after_the_server_s_boot_the_preparation_waits_for_incus_to_start_its_containers() {
    let mut server = Server::new("cloud-boot-starts", SERVER);
    assert_eq!(server.prepare().0.readiness, Readiness::Ready);
    let container = Container {
        status: "Running".to_owned(),
        profiles: vec!["default".to_owned(), objects::PROFILE.to_owned()],
        config: settings(&[("boot.autostart", "true")]),
        devices: Devices::new(),
        source: json!({ "type": "none" }),
        last_used_at: None,
        snapshots: Vec::new(),
    };
    server.model.add_instance(WORKTREES, STARTED, container);
    server.memory = MEMORY - 472 * 1024;
    server.model.hold_starts();
    server.model.reboot();
    thread::scope(|scope| {
        let preparing = scope.spawn(|| server.prepare());
        server.standin.wait_for("not ready yet");
        let asked = server.standin.events().len();
        server.standin.wait_for_since("not ready yet", asked);
        server.model.release_starts();
        assert_eq!(preparing.join().unwrap().0.readiness, Readiness::Ready);
    });
    assert_eq!(server.model.instances(WORKTREES)[STARTED].status, "Ready");
    let shared = (server.memory - objects::MEMORY_KEPT).to_string();
    for project in [WORKTREES, ENVIRONMENTS] {
        let (config, _) = server.model.profile(project, objects::PROFILE).unwrap();
        assert_eq!(config["limits.memory"], shared, "{project}");
    }
}
