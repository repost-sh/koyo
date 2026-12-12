//! The base every container of Koyo's on the host is made from (`docs/cloud.md` 3.1): the
//! container `base-<recipe>` in the project `koyo-environments`, stopped, and its snapshot
//! `ready`. Its recipe (`base.sh`) is run as root in a new container of Incus's Debian 13 image,
//! which its start gave the unit that says its system runs (`run::start`); its name carries the
//! digest of the recipe and that unit, so a change to either makes a new base, and a base whose
//! container has no snapshot yet, an earlier build stopped part way, is built again.

use std::fmt::Write as _;
use std::time::Duration;

use koyo_incus::{Client, IncusError, StateChange};
use koyo_workspace_control::Unready;
use sha2::{Digest as _, Sha256};

use super::prepare::unready;
use super::run::{self, Down};

/// The snapshot a worktree's container is copied from.
pub const SNAPSHOT: &str = "ready";
/// The recipe, run in the base's container.
const RECIPE: &str = include_str!("base.sh");
/// How long the base's container may take to shut down once its recipe is done.
const SHUTDOWN: Duration = Duration::from_secs(120);

/// The base's container: `base-` and its [`recipe`].
pub fn name() -> String {
    format!("base-{}", recipe())
}

/// The recipe's version: the first 12 digits of the SHA-256 of the recipe, the unit that says a
/// container's system runs and its drop-in, all of which the base holds; it names the base, and
/// each environment made from it (`docs/cloud.md` 3.5).
pub fn recipe() -> String {
    let digest = (Sha256::new())
        .chain_update(RECIPE)
        .chain_update(run::READY_UNIT)
        .chain_update(run::READY_WANTED)
        .finalize();
    let mut recipe = String::new();
    for byte in &digest[..6] {
        let _ = write!(recipe, "{byte:02x}");
    }
    recipe
}

/// Whether `client`'s project has the base of this recipe.
pub fn exists(client: &Client) -> Result<bool, IncusError> {
    match client.snapshots(&name()) {
        Ok(snapshots) => Ok(snapshots.iter().any(|snapshot| snapshot.name == SNAPSHOT)),
        Err(error) if error.is_not_found() => Ok(false),
        Err(error) => Err(error),
    }
}

/// Builds the base in `client`'s project: its container made and started, its recipe run, the
/// container stopped and its snapshot taken. A container left by a build that failed is
/// removed.
pub fn build(client: &Client) -> Result<(), Unready> {
    let name = name();
    run::remove(client, &name).map_err(|error| unready(&error))?;
    let built = run::start(client, &name)
        .and_then(|()| run::script(client, &name, RECIPE).map_err(Down::Incus));
    let failed = match built {
        Ok(ran) if ran.status == 0 => None,
        Ok(ran) => Some(Unready::Failed {
            detail: format!("The base image's recipe exited with {}: {}", ran.status, ran.said),
        }),
        Err(Down::Incus(error)) => Some(unready(&error)),
        Err(down) => Some(Unready::Failed {
            detail: format!("The base image couldn't be built. {down}"),
        }),
    };
    if let Some(failed) = failed {
        if let Err(error) = run::remove(client, &name) {
            log::warn!("couldn't remove the base's container a build left: {error}");
        }
        return Err(failed);
    }
    let stop = StateChange::Stop { timeout: SHUTDOWN };
    (client.change_state(&name, stop))
        .and_then(|()| client.create_snapshot(&name, SNAPSHOT))
        .map_err(|error| unready(&error))
}

#[cfg(test)]
mod tests {
    use super::RECIPE;

    #[test]
    fn the_base_runs_debian_s_docker_its_socket_koyo_s_group_with_compose_and_buildx_pinned() {
        let lines: Vec<&str> = RECIPE.lines().collect();
        let has = |line: &str| lines.contains(&line);
        assert!(has("apt-get install --yes docker.io docker-buildx-"), "Debian's engine alone");
        let sums = [
            "  compose=x86_64 compose_sum=cf2713394ca63900da5d00e0be12045634cea93a504e1ab2f2ae24eed7f2d359",
            "  buildx=amd64 buildx_sum=903090816da68f8bc1a2ff5346dd163a5adacfce4548d003c75df42cd47a9bf4",
            "  compose=aarch64 compose_sum=e169103deb35aa6633a78eca0a2a0658275d573dd689a33c839c71badfa00cce",
            "  buildx=arm64 buildx_sum=05c88e0f9152825e609a1cdb391faf14d5f94d23d071eaecb87bae69d98da8b8",
        ];
        assert!(sums.iter().all(|sum| has(sum)), "each release's own hash for each processor");
        let fetched = [
            ("docker-compose", "https://github.com/docker/compose/releases/download/v5.8.1/docker-compose-linux-$compose", "compose_sum"),
            ("docker-buildx", "https://github.com/docker/buildx/releases/download/v0.39.1/buildx-v0.39.1.linux-$buildx", "buildx_sum"),
        ];
        for (plugin, url, sum) in fetched {
            let file = format!("/tmp/{plugin}");
            let curl = "curl --fail --silent --show-error --location --output";
            assert!(has(&format!("{curl} {file} \"{url}\"")), "{plugin} fetched");
            let check = format!("echo \"${sum}  {file}\" | sha256sum --check --quiet >&2");
            assert!(has(&check), "{plugin} checked, a mismatch saying so where the build says why");
            let plugins = "/usr/local/lib/docker/cli-plugins";
            assert!(has(&format!("install -D --mode=0755 {file} {plugins}/{plugin}")));
        }
        assert!(has("systemctl enable docker.service docker.socket"));
        let drop_in = "/etc/systemd/system/docker.socket.d/koyo.conf";
        assert!(has(&format!("printf '%s\\n' '[Socket]' 'SocketGroup=koyo' >{drop_in}")));
        assert!(!RECIPE.contains("usermod"), "koyo's execs carry no group but its own");
    }

    #[test]
    fn every_download_the_base_checks_says_a_mismatch_where_its_build_says_why() {
        let checks: Vec<&str> = (RECIPE.lines())
            .filter(|line| line.contains("sha256sum --check"))
            .collect();
        assert_eq!(checks.len(), 3, "Compose, buildx and the Nix installer: {checks:?}");
        for check in checks {
            assert!(check.ends_with(" >&2"), "its FAILED line on stderr: {check}");
        }
    }
}
