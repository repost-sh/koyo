//! Having another host of the pool update to this Koyo's release (`docs/remote.md` 7.6), as the
//! app's Settings page asks it: through this host's gateway, which makes the request whatever
//! wire number the other speaks, and passes on each step it takes.

use koyo_daemon::service::Manager;
use koyo_gateway_control::update::{Artifact, Daemon, Outcome, Request, Said, Step, Terminal};
use koyo_gateway_control::{Member, Release};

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
    /// Asks `member` to update to this Koyo's release: a Linux host with its processor's of
    /// `artifacts`, the Linux artifacts this release carries; ending what runs there only if
    /// `end_terminals`. Tells `step` each step it takes. How it ended, as the host said it, or
    /// updated once the host restarted its gateway into the release as its last act; why else it
    /// couldn't, a sentence.
    pub fn update(
        &self,
        member: &Member,
        artifacts: Vec<Artifact>,
        end_terminals: bool,
        step: &mut dyn FnMut(Step),
        may: Blocking<'_>,
    ) -> Result<Outcome, String> {
        let client = self.gateway_client(may)?;
        let version: Release = self.release.parse()?;
        let request = Request {
            version,
            artifacts,
            end_terminals,
        };
        let asking = format!("ask {} to update", member.name);
        let updating =
            (client.update(member.device, request)).map_err(|error| told(error, &asking))?;
        let mut last = None;
        for said in updating {
            match said.map_err(|error| told(error, &asking))? {
                Said::Step(taken) => {
                    last = Some(taken);
                    step(taken);
                }
                Said::Ended(outcome) => return Ok(outcome),
                Said::Refused(refused) => {
                    return Err(format!("{} refused to update: {refused}.", member.name));
                }
            }
        }
        if last == Some(Step::Restarting(Daemon::Gateway)) {
            Ok(Outcome::Updated)
        } else {
            Err(format!("{} stopped answering as it updated.", member.name))
        }
    }
}
