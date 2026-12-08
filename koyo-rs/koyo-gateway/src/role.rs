//! What this gateway's device is to the pool's harnesses (`docs/hosts.md` 5.2;
//! `koyo_gateway_control::harness_role`), kept in the gateway's folder: a main machine from the
//! code Koyo's window on it showed, a host from its command line's join, the last of them holding.
//! The threads that keep the harnesses, their files and what a process started here is given hear
//! it as it changes, and act as the device now is.

use std::io;

use crossbeam_channel::{Receiver, Sender};
use koyo_gateway_control::GatewayDir;
use koyo_gateway_control::harness_role::{self, HarnessRole};
use parking_lot::Mutex;

/// The device's role, kept in the gateway's folder, and the threads that hear it change.
pub struct KeptRole {
    dir: GatewayDir,
    state: Mutex<State>,
}

struct State {
    role: HarnessRole,
    /// The threads hearing each change.
    hearing: Vec<Sender<HarnessRole>>,
}

impl KeptRole {
    /// The role the folder `dir` keeps, `role`.
    pub fn new(dir: &GatewayDir, role: HarnessRole) -> KeptRole {
        KeptRole {
            dir: dir.clone(),
            state: Mutex::new(State {
                role,
                hearing: Vec::new(),
            }),
        }
    }

    /// Is `role` from now on: keeps it in the folder, then tells each thread hearing.
    pub fn set(&self, role: HarnessRole) -> io::Result<()> {
        let mut state = self.state.lock();
        if state.role == role {
            return Ok(());
        }
        harness_role::save(&self.dir, role)?;
        log::info!("this device's role for the harnesses is now {role:?}");
        state.role = role;
        state.hearing.retain(|told| told.send(role).is_ok());
        Ok(())
    }

    /// The role now, and each change to it from now on.
    pub fn hear(&self) -> (HarnessRole, Receiver<HarnessRole>) {
        let (told, heard) = crossbeam_channel::unbounded();
        let mut state = self.state.lock();
        state.hearing.push(told);
        (state.role, heard)
    }
}
