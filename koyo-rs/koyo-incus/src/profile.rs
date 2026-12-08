//! Profiles, in the client's project: configuration and devices instances take on.

use serde::Deserialize;
use serde_json::json;

use crate::http::Body;
use crate::rest::{decode, json};
use crate::{Client, Config, Devices, IncusError};

#[derive(Deserialize)]
struct Profile {
    #[serde(default)]
    config: Config,
    #[serde(default)]
    devices: Devices,
}

impl Client {
    /// Makes the profile `name` with `config` and `devices`, or, when it exists with others,
    /// replaces its configuration and devices with them. Instances that use it take the change
    /// at once. A profile that has them already is left as it is.
    pub fn put_profile(
        &self,
        name: &str,
        config: &Config,
        devices: &Devices,
    ) -> Result<(), IncusError> {
        let what = format!("put profile {name}");
        let target = self.scoped(&["profiles", name]);
        let found = match self.request(&what, "GET", &target, Vec::new(), Body::Empty) {
            Ok(found) => found,
            Err(error) if error.is_not_found() => {
                let body = json!({ "name": name, "config": config, "devices": devices });
                let profiles = self.scoped(&["profiles"]);
                return self.change(&what, "POST", &profiles, Vec::new(), json(&body));
            }
            Err(error) => return Err(error),
        };
        let profile: Profile = decode(&what, found.metadata)?;
        if profile.config == *config && profile.devices == *devices {
            return Ok(());
        }
        let headers = found
            .etag
            .map(|etag| vec![("If-Match", etag.0)])
            .unwrap_or_default();
        let body = json!({ "config": config, "devices": devices });
        self.change(&what, "PUT", &target, headers, json(&body))
    }
}
