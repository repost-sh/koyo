//! A gateway in the test's own process.

use std::sync::Arc;

use koyo_gateway_control::{KeyPair, Pool, Records};
use koyo_rpc::tls::Identity;

use super::{Gateway, Kept, Machine};
use crate::config::Config;
use crate::contents::Store;
use crate::net::Network;
use crate::updating::Updater;

impl Gateway {
    /// A gateway named `name` in the test's own process, on `network`, in a folder of its own
    /// under `root`, with a new key, a pool of one and no records, updating with `updater`.
    pub fn in_process(
        root: &std::path::Path,
        name: &str,
        network: Box<dyn Network>,
        updater: Option<Box<dyn Updater>>,
    ) -> Arc<Gateway> {
        let dir = root.join("gateway").to_string_lossy().into_owned();
        let args = ["--dir", &dir, "--name", name, "--network", "loopback"];
        let config =
            Config::from_args("0.1.0", env!("KOYO_COMMIT"), args.map(str::to_owned)).unwrap();
        std::fs::create_dir_all(config.dir.root()).unwrap();
        let key = KeyPair::from_seed(&koyo_gateway_control::random().unwrap()).unwrap();
        let identity = Identity::from_pkcs8(key.pkcs8()).unwrap();
        let records = Records::default();
        let kept = Kept {
            pool: Pool::default(),
            contents: Store::open(config.dir.contents(), &records).unwrap(),
            records,
        };
        let machine = Machine {
            stay_awake: None,
            updater,
        };
        let (events, _) = crossbeam_channel::unbounded();
        Gateway::new(config, 0, (key, identity), Some(network), kept, machine, events)
    }
}
