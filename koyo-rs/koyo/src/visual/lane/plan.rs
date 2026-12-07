//! What a run of the lane check does, as the JSON file `KOYO_LANE_PLAN` names says it: the other
//! host it works on, by its name in the pool, the repository and the folder in no repository it
//! types there, and the steps it takes, in their order.

use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::Deserialize;

use crate::visual::Result;

/// A run of the lane check.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Plan {
    /// The other host, as the pool calls it: what its section is headed by.
    pub host: String,
    /// A repository on that host, by its path there: the project the check adds and works in.
    pub project: String,
    /// A folder on that host that's in no repository, which it should refuse as a project.
    pub no_repository: String,
    /// A repository on this Mac, which a terminal runs in while remote access is switched off.
    #[serde(default)]
    pub this_project: Option<PathBuf>,
    /// How long, in seconds, the app and the hosts get to answer a step.
    #[serde(default = "patience")]
    pub patience: u64,
    /// How long, in seconds, the check waits for what's done outside it.
    #[serde(default = "outside")]
    pub outside: u64,
    pub steps: Vec<Step>,
}

/// One step: a row of the QA matrix, by its id, and what the plan gives it.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Step {
    pub id: String,
    /// What the step types or names to tell its own from earlier runs': its id in lower case
    /// when not given.
    #[serde(default)]
    pub marker: Option<String>,
    /// Words that must be on screen besides the row's own.
    #[serde(default)]
    pub expect: Option<String>,
    /// An address a step joins or can't reach.
    #[serde(default)]
    pub address: Option<String>,
    /// A code a step types.
    #[serde(default)]
    pub code: Option<String>,
}

fn patience() -> u64 {
    120
}

fn outside() -> u64 {
    1800
}

impl Plan {
    pub fn read(path: &Path) -> Result<Plan> {
        let text = std::fs::read_to_string(path)
            .map_err(|error| format!("can't read the plan {}: {error}", path.display()))?;
        serde_json::from_str(&text).map_err(|error| format!("the plan doesn't read: {error}"))
    }

    pub fn patience(&self) -> Duration {
        Duration::from_secs(self.patience)
    }

    pub fn outside(&self) -> Duration {
        Duration::from_secs(self.outside)
    }
}

impl Step {
    pub fn marker(&self) -> String {
        self.marker.clone().unwrap_or_else(|| self.id.to_lowercase())
    }
}
