//! Having another host of the pool update to this Koyo's build (`docs/remote.md` 7.6), as the
//! app's Settings page asks it: its gateway's `koyo.pool.v1.PoolService.Update`, called through
//! this host's gateway's hosts socket, which passes on each step it takes.

use koyo_daemon::service::Manager;
use koyo_gateway_control::Build;
use koyo_gateway_control::local::{self, Member};
use koyo_gateway_control::update::{Artifact, Daemon, Heard, Outcome, Request, Step, Terminal};

use super::Remote;
use super::gateway::told;
use crate::blocking::Blocking;

/// What updating a host would end there: its terminals whose process runs, and the titles of
/// its chats at work.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Held {
    pub terminals: Vec<Terminal>,
    pub chats: Vec<String>,
}

impl<M: Manager> Remote<'_, M> {
    /// Asks `member` to update to this Koyo's build: a Linux host with its processor's of
    /// `artifacts`, the Linux artifacts this release carries; ending what runs there only if
    /// `end_terminals`. Tells `step` each step it takes. How it ended, as the host said it, or
    /// updated once the host restarted its gateway into the build as its last act, which ends
    /// the call; why else it couldn't, a sentence.
    pub fn update(
        &self,
        member: &Member,
        artifacts: Vec<Artifact>,
        end_terminals: bool,
        step: &mut dyn FnMut(Step),
        may: Blocking<'_>,
    ) -> Result<Outcome, String> {
        let hosts = self.hosts_socket(may)?;
        let build = Build {
            release: self.release.parse()?,
            commit: crate::COMMIT.parse()?,
        };
        let request = Request {
            build,
            artifacts,
            end_terminals,
        };
        let asking = format!("ask {} to update", member.name);
        let updating = local::update(hosts, member.device, request)
            .map_err(|failure| told(&failure, &asking))?;
        let mut last = None;
        for heard in updating {
            match heard {
                Ok(Heard::Step(taken)) => {
                    last = Some(taken);
                    step(taken);
                }
                Ok(Heard::Ended(outcome)) => return Ok(outcome),
                Err(_) if last == Some(Step::Restarting(Daemon::Gateway)) => break,
                Err(failure) => return Err(told(&failure, &asking)),
            }
        }
        if last == Some(Step::Restarting(Daemon::Gateway)) {
            Ok(Outcome::Updated)
        } else {
            Err(format!("{} stopped answering as it updated.", member.name))
        }
    }
}
