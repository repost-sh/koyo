//! The server: which API and which Incus answer, whether they trust the client, whether Incus
//! is ready, and the machine Incus runs on.

use std::time::{Duration, Instant};

use serde::Deserialize;

use crate::error::Cause;
use crate::http::Body;
use crate::rest::Target;
use crate::{Client, IncusError};

/// How often [`Client::wait_ready`] asks Incus again whether it's ready, as `incus admin
/// waitready` does.
const ASKED_AGAIN: Duration = Duration::from_millis(500);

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

/// The machine Incus runs on, as Incus counts it (`GET /1.0/resources`). Its memory isn't
/// read: Incus counts what's installed, which is more than the kernel has (`MemTotal`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Resources {
    /// Its processor threads, each a CPU a container's `limits.cpu` names by number from 0.
    pub cores: u32,
}

#[derive(Deserialize)]
struct Machine {
    cpu: Total,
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

    /// Waits for Incus to say it's ready (`GET /internal/ready`), asking again every half second
    /// as `incus admin waitready` does, until `until`: whether it is by then. Incus answers its
    /// API as it starts, then starts the instances it starts then, one by one, and only says
    /// it's ready once it has; until then, each of those is busy starting, and Incus refuses a
    /// change to a profile it uses.
    pub fn wait_ready(&self, until: Instant) -> Result<bool, IncusError> {
        let target = Target::internal(&["ready"]);
        loop {
            let asked = self.request("ask whether Incus is ready", "GET", &target, Vec::new(), Body::Empty);
            match asked {
                Ok(_) => return Ok(true),
                Err(IncusError { cause: Cause::Incus { code: 503, .. }, .. }) => {}
                Err(error) => return Err(error),
            }
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Ok(false);
            }
            std::thread::park_timeout(ASKED_AGAIN.min(left));
        }
    }

    /// The machine Incus runs on: its processor threads.
    pub fn resources(&self) -> Result<Resources, IncusError> {
        let what = "read the server's resources";
        let machine: Machine = self.read(what, &Target::new(&["resources"]))?;
        let total = machine.cpu.total;
        let cores = u32::try_from(total)
            .map_err(|error| IncusError::answer(what, format!("{total} CPUs: {error}")))?;
        Ok(Resources { cores })
    }
}
