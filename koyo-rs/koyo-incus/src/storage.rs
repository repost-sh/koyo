//! Storage pools, the server's own: where instances' disks are.

use serde::Deserialize;
use serde_json::json;

use crate::rest::{Target, json};
use crate::{Client, Config, IncusError};

/// A pool's space, in bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub struct Space {
    pub used: u64,
    pub total: u64,
}

#[derive(Deserialize)]
struct Resources {
    space: Space,
}

impl Client {
    /// Makes the pool `name` with `driver` ("btrfs"), `size` bytes (the size of a pool kept on
    /// a file) and the rest of its `config`.
    pub fn create_pool(
        &self,
        name: &str,
        driver: &str,
        size: u64,
        config: &Config,
    ) -> Result<(), IncusError> {
        let what = format!("create storage pool {name}");
        let mut config = config.clone();
        config.insert("size".to_owned(), size.to_string());
        let body = json!({ "name": name, "driver": driver, "config": config });
        let target = Target::new(&["storage-pools"]);
        self.change(&what, "POST", &target, Vec::new(), json(&body))
    }

    /// How much of the pool `name` is used, of how much.
    pub fn pool_space(&self, name: &str) -> Result<Space, IncusError> {
        let what = format!("read storage pool {name}'s space");
        let target = Target::new(&["storage-pools", name, "resources"]);
        let resources: Resources = self.read(&what, &target)?;
        Ok(resources.space)
    }
}
