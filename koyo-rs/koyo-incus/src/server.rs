//! The server: which API and which Incus answer, and whether they trust the client.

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
}
