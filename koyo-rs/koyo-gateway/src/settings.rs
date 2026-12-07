//! The gateway's settings, in its folder (`GatewayDir::settings`): the port it listens on, and,
//! on a Mac, whether it stays awake while plugged in. Read once at start. An install is given a
//! port other than 6278 here (`docs/remote.md` 5.2): a dev build is an install of its own, and
//! listens on its own (`script/install-dev`). A setting the file doesn't name has its default.

use std::io;

use koyo_gateway_control::{DEFAULT_PORT, GatewayDir, kept};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// The TCP port it listens on; 0 has the system pick one, as tests do.
    pub port: u16,
    /// Whether it holds off idle sleep while the Mac is plugged in (`awake`).
    pub stay_awake: bool,
}

impl Default for Settings {
    fn default() -> Settings {
        Settings {
            port: DEFAULT_PORT,
            stay_awake: false,
        }
    }
}

impl Settings {
    /// The settings in `dir`, the defaults where there's no file.
    pub fn load(dir: &GatewayDir) -> io::Result<Settings> {
        kept::load(&dir.settings())
    }

    /// Keeps these as the settings in `dir`: a Mac's option to stay awake is the one changed
    /// while the gateway runs.
    #[cfg(target_os = "macos")]
    pub fn save(self, dir: &GatewayDir) -> io::Result<()> {
        kept::save(&dir.settings(), &self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_setting_the_file_leaves_out_has_its_default() {
        let read = |text: &str| serde_json::from_str::<Settings>(text).unwrap();
        assert_eq!(read("{}"), Settings::default());
        assert_eq!(read(r#"{"stay_awake": true}"#).port, 6278);
        assert_eq!(
            read(r#"{"port": 6279}"#),
            Settings {
                port: 6279,
                stay_awake: false,
            }
        );
    }
}
