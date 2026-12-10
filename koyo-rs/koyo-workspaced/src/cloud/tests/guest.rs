//! What a container's own system answers the tests, as far as its start goes: the wait for it to
//! be up, which fails in one Incus doesn't read as having said its system runs. That's Koyo's
//! rule, which the stand-in enforces, rather than the guest's own: Incus forgets a system said it
//! runs as it restarts, while the system runs on.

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
