//! This machine's settings for its own agent host (`docs/remote.md` 6.5): where each agent's
//! program is, the Antigravity profile in use, and how each provider's own CLI starts. A host
//! never knows which device calls, so only someone on the machine sets them: this Koyo writes
//! them to `machine.json` in its host's folder, from its settings and accounts, and has the host
//! read them again. A host of another machine has that machine's.

use gpui_kit::Context;
use koyo_agent::methods::Machine;

use super::Chats;
use crate::{kept_file, settings};

impl Chats {
    /// Writes what Koyo's settings and accounts say of this machine for its own host, if that's
    /// news, then has a host reached now read it; one reached later reads it as it connects.
    pub(super) fn write_machine(&mut self, cx: &mut Context<Self>) {
        let Some(own) = self.own_host(cx).cloned() else {
            return;
        };
        let settings = settings::get(cx);
        let machine = Machine {
            claude_path: settings.claude_path.clone(),
            antigravity_path: settings.antigravity_path.clone(),
            antigravity_profile: crate::accounts::active_antigravity_profile(cx),
            antigravity_sandbox: settings.antigravity_sandbox,
            gemini_path: settings.gemini_path.clone(),
            grok_path: settings.grok_path.clone(),
            opencode_path: settings.opencode_path.clone(),
            cli: settings.cli_machine(),
        };
        if self.written_machine.as_ref() == Some(&machine) {
            return;
        }
        let json = match serde_json::to_vec_pretty(&machine) {
            Ok(json) => json,
            Err(error) => return log::error!("couldn't write this machine's settings: {error}"),
        };
        self.written_machine = Some(machine);
        let written = kept_file::write(koyo_daemon::agent_host::machine_file(own.dir()), json, cx);
        cx.spawn(async move |_, _| {
            if written.await.is_err() {
                return;
            }
            let Some(read) = own.reload_machine() else {
                return;
            };
            if let Err(error) = read.await {
                log::warn!("having the host read this machine's settings: {error}");
            }
        })
        .detach();
    }
}
