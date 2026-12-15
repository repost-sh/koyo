//! A worktree's container's door (`docs/cloud.md`): the socket the server's gateway keeps for the
//! container, which the container's proxy device makes its `<data>/gateway/door.sock`
//! (`devices`), its processes' one way out to Koyo. The service has the gateway open it as it
//! makes the container and each time the container starts, and close it as it removes the
//! container. The gateway keeps a door open across its own restarts.

use super::Service;

impl Service {
    /// Has the gateway open the door of the container `name`: why it couldn't.
    pub(crate) fn open_door(&self, name: &str) -> Result<(), String> {
        let gateway = koyo_gateway_control::connect(&self.gateway).map_err(|error| {
            format!("Koyo's gateway can't be reached to open {name}'s door: {error}")
        })?;
        (gateway.open_door(name))
            .map_err(|failure| format!("Koyo's gateway didn't open {name}'s door: {failure}"))
    }

    /// Has the gateway close the door of the container `name`: why it couldn't.
    pub(crate) fn close_door(&self, name: &str) -> Result<(), String> {
        let gateway = koyo_gateway_control::connect(&self.gateway).map_err(|error| {
            format!("Koyo's gateway can't be reached to close {name}'s door: {error}")
        })?;
        (gateway.close_door(name))
            .map_err(|failure| format!("Koyo's gateway didn't close {name}'s door: {failure}"))
    }
}
