//! Networks Incus manages. A bridge is always the default project's: Incus refuses one in a
//! project with networks of its own (`features.networks`), and gives a project without them the
//! default project's, which the client's requests then reach.

use serde::Deserialize;
use serde_json::json;

use crate::rest::json;
use crate::{Client, Config, IncusError};

/// A network, as Incus describes it.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Network {
    pub name: String,
    /// "bridge", "physical", "loopback"…
    #[serde(rename = "type")]
    pub kind: String,
    /// Whether Incus made it, and keeps its configuration.
    pub managed: bool,
    /// "Created", once it's up.
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub config: Config,
}

impl Client {
    /// Makes the bridge `name`, which Incus manages, with `config` ("ipv4.nat", …).
    pub fn create_bridge(&self, name: &str, config: &Config) -> Result<(), IncusError> {
        let what = format!("create network {name}");
        let body = json!({ "name": name, "type": "bridge", "config": config });
        let target = self.scoped(&["networks"]);
        self.change(&what, "POST", &target, Vec::new(), json(&body))
    }

    /// The network `name`.
    pub fn network(&self, name: &str) -> Result<Network, IncusError> {
        let what = format!("read network {name}");
        self.read(&what, &self.scoped(&["networks", name]))
    }
}
