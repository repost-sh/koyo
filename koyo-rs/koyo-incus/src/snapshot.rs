//! An instance's snapshots: its disk as it was, kept to copy from (F05).

use serde::Deserialize;
use serde_json::json;

use crate::http::Body;
use crate::rest::json;
use crate::{Client, IncusError};

/// A snapshot, as Incus describes it.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Snapshot {
    /// Its own name, its instance's apart.
    pub name: String,
    /// When it was made, in RFC 3339.
    pub created_at: String,
}

impl Client {
    /// Takes the snapshot `snapshot` of the instance `instance`'s disk, without its memory.
    pub fn create_snapshot(&self, instance: &str, snapshot: &str) -> Result<(), IncusError> {
        let what = format!("snapshot instance {instance} as {snapshot}");
        let body = json!({ "name": snapshot, "stateful": false });
        let target = self.scoped(&["instances", instance, "snapshots"]);
        self.change(&what, "POST", &target, Vec::new(), json(&body))
    }

    /// The instance `instance`'s snapshots.
    pub fn snapshots(&self, instance: &str) -> Result<Vec<Snapshot>, IncusError> {
        let what = format!("list instance {instance}'s snapshots");
        let target = self
            .scoped(&["instances", instance, "snapshots"])
            .query("recursion", "1");
        self.read(&what, &target)
    }

    /// Deletes the instance `instance`'s snapshot `snapshot`.
    pub fn delete_snapshot(&self, instance: &str, snapshot: &str) -> Result<(), IncusError> {
        let what = format!("delete snapshot {snapshot} of instance {instance}");
        let target = self.scoped(&["instances", instance, "snapshots", snapshot]);
        self.change(&what, "DELETE", &target, Vec::new(), Body::Empty)
    }
}
