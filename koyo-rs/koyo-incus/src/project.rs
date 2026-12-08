//! The client's project: Incus's own namespace for Koyo's instances, profiles and images.

use serde::Deserialize;
use serde_json::json;

use crate::http::Body;
use crate::rest::{Target, decode, json};
use crate::{Client, Config, IncusError};

#[derive(Deserialize)]
struct Project {
    #[serde(default)]
    config: Config,
}

impl Client {
    /// Makes the client's project when it's missing, with `features` (its `features.*` keys),
    /// and sets those an existing project has otherwise. Incus refuses to change a feature of a
    /// project that holds anything but its default profile.
    pub fn ensure_project(&self, features: &Config) -> Result<(), IncusError> {
        let what = format!("ensure project {}", self.project);
        let target = Target::new(&["projects", &self.project]);
        let found = match self.request(&what, "GET", &target, Vec::new(), Body::Empty) {
            Ok(found) => found,
            Err(error) if error.is_not_found() => {
                let body = json!({ "name": self.project, "config": features });
                let projects = Target::new(&["projects"]);
                return self.change(&what, "POST", &projects, Vec::new(), json(&body));
            }
            Err(error) => return Err(error),
        };
        let project: Project = decode(&what, found.metadata)?;
        let differs = features
            .iter()
            .any(|(key, value)| project.config.get(key) != Some(value));
        if !differs {
            return Ok(());
        }
        let headers = found
            .etag
            .map(|etag| vec![("If-Match", etag.0)])
            .unwrap_or_default();
        let body = json!({ "config": features });
        self.change(&what, "PATCH", &target, headers, json(&body))
    }
}
