//! Where the gateway keeps its files, which its clients need to find it: under the app's data
//! folder, `~/Library/Application Support/codes.koyo.desktop/gateway/` on macOS, or wherever
//! `KOYO_DATA_DIR` points, as the other daemons' are. `docs/remote.md` 5.1.

use std::path::{Path, PathBuf};

use koyo_daemon::DaemonDir;

/// The gateway's folder and the files in it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GatewayDir {
    root: PathBuf,
}

impl GatewayDir {
    /// The folder the environment points to, or the platform's; `None` when the platform
    /// has no data directory for this user.
    pub fn from_env() -> Option<GatewayDir> {
        Some(GatewayDir::in_data(&koyo_daemon::data_dir()?))
    }

    /// The gateway's folder in the data folder `data`, where the other daemons of that folder
    /// find what it keeps for them.
    pub fn in_data(data: &Path) -> GatewayDir {
        GatewayDir::at(koyo_daemon::gateway::folder(data))
    }

    pub fn at(root: impl Into<PathBuf>) -> GatewayDir {
        GatewayDir { root: root.into() }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// The files every daemon of the app's keeps: its socket, its locks and its log.
    pub fn daemon(&self) -> DaemonDir {
        DaemonDir::new(&self.root, "gateway")
    }

    /// The socket local callers reach the gateway on, mode 0600.
    pub fn socket(&self) -> PathBuf {
        self.daemon().socket()
    }

    /// The socket this user's processes reach other hosts' services on, mode 0600: each call
    /// names its host by the key in its `:authority`, and the gateway passes it on over its own
    /// connection to that host (`koyo_rpc::channel::to_host`).
    pub fn hosts(&self) -> PathBuf {
        self.root.join("gateway.hosts.sock")
    }

    /// The folder of the containers' doors, the record of which are open: the gateway listens on
    /// each socket in it as it starts, and the workspace service opens and closes them
    /// (`OpenDoor`, `CloseDoor`).
    pub fn doors(&self) -> PathBuf {
        self.root.join("doors")
    }

    /// The door of the container `name`, mode 0600, which the container's proxy device connects
    /// its `door.sock` to (`koyo_daemon::gateway::door`).
    pub fn door(&self, name: &str) -> PathBuf {
        self.doors().join(format!("{name}.sock"))
    }

    pub fn log(&self) -> PathBuf {
        self.daemon().log()
    }

    /// The device's private key, PKCS#8, readable by its user alone.
    pub fn key(&self) -> PathBuf {
        self.root.join("device.key")
    }

    /// This host's copy of the pool, JSON.
    pub fn pool(&self) -> PathBuf {
        self.root.join("pool.json")
    }

    /// This host's copy of the pool's records (`koyo_pool_api::records`): a folder of a
    /// JSON file per kind, named by the kind's bytes in hex, as a kind is any text a device
    /// writes.
    pub fn records(&self) -> PathBuf {
        self.root.join("records")
    }

    /// What a process the terminal daemon or the agent host starts on this machine is given,
    /// JSON, which the gateway's process keeps and the other daemons read (`crate::start`).
    pub fn start_environment(&self) -> PathBuf {
        self.root.join("start-environment.json")
    }

    /// What this device is as a host, JSON: the main machine it follows and what a process
    /// started on it is given of Koyo's copies, which the gateway keeps from the pool's record of
    /// whom it follows, and whatever finds a harness on the machine and starts a process reads
    /// (`crate::as_host`).
    pub fn as_host(&self) -> PathBuf {
        self.root.join("as-host.json")
    }

    /// What a host last wrote of each of its main machine's listed files into Koyo's copies'
    /// folders, JSON, which only its gateway reads.
    pub fn harness_files(&self) -> PathBuf {
        self.root.join("harness-files.json")
    }

    /// The folder of the contents the records name, a file each, named by its SHA-256 in hex
    /// (`koyo_pool_api::contents`), readable by its user alone.
    pub fn contents(&self) -> PathBuf {
        self.root.join("contents")
    }

    /// The gateway's settings, JSON: the port it listens on, and, on a Mac, whether to stay
    /// awake while plugged in.
    pub fn settings(&self) -> PathBuf {
        self.root.join("settings.json")
    }
}
