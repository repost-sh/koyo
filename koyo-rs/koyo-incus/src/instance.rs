//! Instances, in the client's project: Koyo's are containers.

use std::collections::BTreeMap;
use std::time::Duration;

use serde::Deserialize;
use serde_json::json;

use crate::http::Body;
use crate::rest::{Etag, decode, json};
use crate::{Client, Config, Devices, IncusError};

/// What a new instance is made from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source<'a> {
    /// An image from a remote image server, which Incus downloads and keeps: `images:debian/13`
    /// is `server` `"https://images.linuxcontainers.org"`, `protocol` `"simplestreams"` and
    /// `alias` `"debian/13"`.
    Image {
        server: &'a str,
        protocol: &'a str,
        alias: &'a str,
    },
    /// A copy of the snapshot `snapshot` of `instance` in the project `project`, which shares the
    /// snapshot's blocks until either changes them. It takes the snapshot's devices, and its
    /// configuration but the volatile keys Incus keeps to their instance: the new instance's
    /// own are set over them.
    Snapshot {
        project: &'a str,
        instance: &'a str,
        snapshot: &'a str,
    },
}

/// A container to make.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NewInstance<'a> {
    pub name: &'a str,
    pub source: Source<'a>,
    /// The profiles it takes on, in order: each overrides the ones before.
    pub profiles: &'a [&'a str],
    /// Its own configuration, over its profiles' and what it takes from its source.
    pub config: &'a Config,
    /// Its own devices, by name, over its profiles' and those it takes from its source.
    pub devices: &'a Devices,
}

/// An instance, as Incus describes it.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Instance {
    pub name: String,
    /// "Running"; "Ready", running, once its system has said so through Incus's guest API
    /// (`/dev/incus`); "Stopped", "Frozen", "Error".
    pub status: String,
    /// Its own configuration, its profiles' apart: Koyo's `user.*` keys are in it.
    #[serde(default)]
    pub config: Config,
    /// Its own devices, its profiles' apart.
    #[serde(default)]
    pub devices: Devices,
    #[serde(default)]
    pub profiles: Vec<String>,
    /// When it last started, in RFC 3339: Go's zero time, `0001-01-01T00:00:00Z`, until it has.
    pub last_used_at: String,
    /// What it is doing now.
    #[serde(default)]
    pub state: Option<State>,
}

impl Instance {
    /// Whether it runs: "Running", or "Ready".
    pub fn runs(&self) -> bool {
        matches!(self.status.as_str(), "Running" | "Ready")
    }
}

/// What an instance is doing now.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct State {
    pub status: String,
    /// Its network interfaces, by name, while it runs.
    #[serde(default)]
    pub network: Option<BTreeMap<String, Interface>>,
}

/// One of an instance's network interfaces.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Interface {
    #[serde(default)]
    pub addresses: Vec<Address>,
}

/// An address an instance's interface has.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Address {
    /// "inet" or "inet6".
    pub family: String,
    pub address: String,
}

/// A change to whether an instance runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StateChange {
    Start,
    /// Asks it to shut down, and fails if it is still running after `timeout`. A timeout of
    /// zero stops it at once, as [`StateChange::ForceStop`] does.
    Stop { timeout: Duration },
    /// Stops it at once.
    ForceStop,
}

impl Client {
    /// Makes the container `new` describes, stopped.
    pub fn create_instance(&self, new: &NewInstance<'_>) -> Result<(), IncusError> {
        let what = format!("create instance {}", new.name);
        let source = match new.source {
            Source::Image {
                server,
                protocol,
                alias,
            } => json!({ "type": "image", "server": server, "protocol": protocol, "alias": alias }),
            Source::Snapshot {
                project,
                instance,
                snapshot,
            } => json!({
                "type": "copy", "source": format!("{instance}/{snapshot}"), "project": project,
            }),
        };
        let body = json!({
            "name": new.name,
            "type": "container",
            "source": source,
            "profiles": new.profiles,
            "config": new.config,
            "devices": new.devices,
        });
        let target = self.scoped(&["instances"]);
        self.change(&what, "POST", &target, Vec::new(), json(&body))
    }

    /// Every instance of the client's project, with its configuration and state.
    pub fn instances(&self) -> Result<Vec<Instance>, IncusError> {
        let target = self.scoped(&["instances"]).query("recursion", "2");
        self.read("list instances", &target)
    }

    /// The instance `name`, with its state, and its [`Etag`] for a change.
    pub fn instance(&self, name: &str) -> Result<(Instance, Etag), IncusError> {
        let what = format!("read instance {name}");
        let target = self.scoped(&["instances", name]).query("recursion", "1");
        let answer = self.request(&what, "GET", &target, Vec::new(), Body::Empty)?;
        let Some(etag) = answer.etag else {
            return Err(IncusError::answer(&what, "an instance without its ETag"));
        };
        Ok((decode(&what, answer.metadata)?, etag))
    }

    /// Sets the keys of `config` in the instance `name`'s own configuration, leaving the others
    /// as they are, unless it changed since it was read as `etag`.
    pub fn update_instance_config(
        &self,
        name: &str,
        etag: &Etag,
        config: &Config,
    ) -> Result<(), IncusError> {
        let what = format!("configure instance {name}");
        let target = self.scoped(&["instances", name]);
        let headers = vec![("If-Match", etag.0.clone())];
        let body = json!({ "config": config });
        self.change(&what, "PATCH", &target, headers, json(&body))
    }

    /// Starts or stops the instance `name`.
    pub fn change_state(&self, name: &str, change: StateChange) -> Result<(), IncusError> {
        let (what, body) = match change {
            StateChange::Start => (format!("start instance {name}"), json!({ "action": "start" })),
            StateChange::Stop { timeout } => (
                format!("stop instance {name}"),
                json!({ "action": "stop", "timeout": timeout.as_secs(), "force": false }),
            ),
            StateChange::ForceStop => (
                format!("stop instance {name}"),
                json!({ "action": "stop", "force": true }),
            ),
        };
        let target = self.scoped(&["instances", name, "state"]);
        self.change(&what, "PUT", &target, Vec::new(), json(&body))
    }

    /// Deletes the instance `name`, stopped, with its snapshots.
    pub fn delete_instance(&self, name: &str) -> Result<(), IncusError> {
        let what = format!("delete instance {name}");
        let target = self.scoped(&["instances", name]);
        self.change(&what, "DELETE", &target, Vec::new(), Body::Empty)
    }
}
