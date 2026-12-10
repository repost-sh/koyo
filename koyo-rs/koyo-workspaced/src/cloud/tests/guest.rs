//! What a container's own system answers the tests, as far as its start goes: the wait for it to
//! be up, which fails in one whose system hasn't said it runs, as it would there; and how long a
//! test holds a container's system starting.

use std::thread;
use std::time::{Duration, Instant};

use koyo_incus::testing::{Exec, Model, Program};

use crate::cloud::run::UP;

/// Whether `argv` is the wait for a container to be up, as root.
pub(in crate::cloud) fn waits_for_up(argv: &[String]) -> bool {
    argv == ["sh", "-c", UP]
}

/// Whether the system of the container `exec` runs in has said it runs, as the model reads it:
/// what Koyo waits for before it runs anything else in it but the ask to say so.
pub(in crate::cloud) fn said_it_runs(model: &Model, exec: &Exec) -> bool {
    (model.instances(&exec.project).get(&exec.instance))
        .is_some_and(|container| container.status == "Ready")
}

/// What the wait for a container to be up says when it runs before its system said it runs:
/// systemd hasn't set up `/run/systemd` yet, and `systemctl` reads the system as offline.
pub(in crate::cloud) fn offline() -> Program {
    let stderr = b"systemd says the system is offline.\n".to_vec();
    Program::Exits { status: 2, stdout: Vec::new(), stderr }
}

/// How long a test keeps a container's system it holds ([`Model::hold_ready`]) starting before
/// it lets it say it runs: long enough that what doesn't wait for it runs in it meanwhile, where
/// the wait for it to be up fails ([`offline`]).
const BOOTING: Duration = Duration::from_millis(300);

/// Waits while a container's system the test holds is starting ([`BOOTING`]).
pub(in crate::cloud) fn booting() {
    let booted = Instant::now() + BOOTING;
    while let Some(left) = booted.checked_duration_since(Instant::now()) {
        thread::park_timeout(left);
    }
}
