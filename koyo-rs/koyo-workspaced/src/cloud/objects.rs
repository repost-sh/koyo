//! Koyo's Incus objects (`docs/cloud.md` 3.1, 3.4): the storage pool `koyo`, a btrfs pool on a
//! file sized to the disk's free space less what the system keeps; the bridge `koyobr0`, with
//! NAT, in the default project, as a bridge can't be in another; the projects `koyo` and
//! `koyo-environments`, which use the default project's networks and keep images and profiles
//! of their own; and in each the profile `koyo`, which every container of Koyo's takes: the
//! machine but its first core and 3 GiB, its disk in the pool, and its network the bridge, each
//! container's port isolated from the others'; and, unprivileged as it stays, nesting, with the
//! `mknod` and `setxattr` calls Incus answers for it, which Docker in the container needs.

use koyo_incus::{Client, Config, Devices, IncusError};
use koyo_workspace_control::Unready;

/// Koyo's storage pool.
pub const POOL: &str = "koyo";
/// Koyo's bridge, its containers' network.
pub const BRIDGE: &str = "koyobr0";
/// The profile every container of Koyo's takes, in each of its projects.
pub const PROFILE: &str = "koyo";
/// The disk Koyo leaves to the system: 20 GB.
pub const DISK_KEPT: u64 = 20_000_000_000;
/// The memory Koyo leaves to the system: 3 GiB.
pub const MEMORY_KEPT: u64 = 3 << 30;

/// What the profile `koyo` holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Profile {
    pub config: Config,
    pub devices: Devices,
}

/// The size of Koyo's storage pool on a disk with `free` bytes free: all of it but what the
/// system keeps.
pub fn pool_size(free: u64) -> Result<u64, Unready> {
    free.checked_sub(DISK_KEPT)
        .filter(|size| *size > 0)
        .ok_or(Unready::NoSpace {
            free,
            keeps: DISK_KEPT,
        })
}

/// Makes Koyo's storage pool, of `size` bytes, on a file.
pub fn make_pool(server: &Client, size: u64) -> Result<(), IncusError> {
    server.create_pool(POOL, "btrfs", size, &Config::new())
}

/// Makes Koyo's bridge when it's missing.
pub fn bridge(server: &Client) -> Result<(), IncusError> {
    match server.network(BRIDGE) {
        Ok(_) => Ok(()),
        Err(error) if error.is_not_found() => server.create_bridge(BRIDGE, &settings(&[
            ("ipv4.address", "auto"),
            ("ipv4.nat", "true"),
            ("ipv6.address", "auto"),
            ("ipv6.nat", "true"),
        ])),
        Err(error) => Err(error),
    }
}

/// The profile `koyo` on a machine of `cores` processor threads whose kernel has `memory`
/// (`MemTotal`): containers pinned to every core but the first, none pinned on a machine of one;
/// each one's memory capped hard at the kernel's total less what the system keeps; each one
/// nesting Docker's containers.
pub fn profile(cores: u32, memory: u64) -> Result<Profile, Unready> {
    let shared = (memory.checked_sub(MEMORY_KEPT))
        .filter(|shared| *shared > 0)
        .ok_or(Unready::NoMemory {
            total: memory,
            keeps: MEMORY_KEPT,
        })?;
    let mut config = settings(&[
        ("limits.memory.enforce", "hard"),
        ("security.nesting", "true"),
        ("security.syscalls.intercept.mknod", "true"),
        ("security.syscalls.intercept.setxattr", "true"),
    ]);
    config.insert("limits.memory".to_owned(), shared.to_string());
    if cores > 1 {
        config.insert("limits.cpu".to_owned(), format!("1-{}", cores - 1));
    }
    let devices = Devices::from([
        (
            "root".to_owned(),
            settings(&[("type", "disk"), ("path", "/"), ("pool", POOL)]),
        ),
        (
            "eth0".to_owned(),
            settings(&[
                ("type", "nic"),
                ("name", "eth0"),
                ("network", BRIDGE),
                ("security.port_isolation", "true"),
            ]),
        ),
    ]);
    Ok(Profile { config, devices })
}

/// Makes the project `client` speaks for when it's missing, with the features Koyo's projects
/// have, and gives it the profile `koyo` as `profile` says, unless it has it already.
pub fn project(client: &Client, profile: &Profile) -> Result<(), IncusError> {
    client.ensure_project(&settings(&[
        ("features.images", "true"),
        ("features.profiles", "true"),
        ("features.networks", "false"),
    ]))?;
    client.put_profile(PROFILE, &profile.config, &profile.devices)
}

fn settings(pairs: &[(&str, &str)]) -> Config {
    pairs
        .iter()
        .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
        .collect()
}
