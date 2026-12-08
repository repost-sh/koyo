//! The server: which API and which Incus answer, whether they trust the client, and the machine
//! Incus runs on.

use serde::Deserialize;

use crate::rest::Target;
use crate::{Client, IncusError};

/// What the server says of itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Server {
    /// The REST API's version: "1.0".
    pub api_version: String,
    pub auth: Auth,
    /// Incus's own version, "6.0.4", which it tells only a client it trusts.
    pub version: Option<String>,
}

/// Whether the server trusts the client. On its unix socket it trusts whoever may open it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Auth {
    Trusted,
    Untrusted,
}

/// The machine Incus runs on, as Incus counts it (`GET /1.0/resources`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Resources {
    /// Its processor threads, each a CPU a container's `limits.cpu` names by number from 0.
    pub cores: u32,
    /// Its memory, in bytes.
    pub memory: u64,
}

#[derive(Deserialize)]
struct Machine {
    cpu: Total,
    memory: Total,
}

#[derive(Deserialize)]
struct Total {
    total: u64,
}

#[derive(Deserialize)]
struct Answered {
    api_version: String,
    auth: Auth,
    #[serde(default)]
    environment: Option<Environment>,
}

#[derive(Deserialize)]
struct Environment {
    server_version: String,
}

impl Client {
    /// What the server says of itself (`GET /1.0`).
    pub fn server(&self) -> Result<Server, IncusError> {
        let answered: Answered = self.read("read the server", &Target::new(&[]))?;
        Ok(Server {
            api_version: answered.api_version,
            auth: answered.auth,
            version: answered
                .environment
                .map(|environment| environment.server_version),
        })
    }

    /// The machine Incus runs on: its processor threads and memory.
    pub fn resources(&self) -> Result<Resources, IncusError> {
        let what = "read the server's resources";
        let machine: Machine = self.read(what, &Target::new(&["resources"]))?;
        let total = machine.cpu.total;
        let cores = u32::try_from(total)
            .map_err(|error| IncusError::answer(what, format!("{total} CPUs: {error}")))?;
        Ok(Resources {
            cores,
            memory: machine.memory.total,
        })
    }
}
