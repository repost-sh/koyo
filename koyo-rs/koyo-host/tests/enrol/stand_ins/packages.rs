//! The package managers the script knows and what they install, as the server's state has them:
//! git, Incus and btrfs-progs.

use std::path::Path;

use super::{Incus, State, logging, stand_in};

/// git, Incus and btrfs-progs' `mkfs.btrfs` as the server has them, and the package manager
/// that installs them, which installs only where told to answer yes itself, as it would wait on
/// the person otherwise: `install -y` (apt-get's with debconf told to ask nothing,
/// `DEBIAN_FRONTEND=noninteractive`, too), dnf's `install -y`, zypper's `--non-interactive
/// install`, pacman's `-S --noconfirm`. Told so, on `git` it puts git in `bin`; on Incus and
/// btrfs-progs both, Incus's package being `incus-base` on Debian, both, and it starts Incus's
/// socket unit as Debian's package does, which starts nothing that runs already; and on
/// `btrfs-progs`, `mkfs.btrfs`. Incus's client gives its version, and answers `info local:`
/// where Incus answers at its socket, else says it doesn't.
pub(super) fn write(bin: &Path, kept: &Path, state: State, calls: &Path) {
    let kept = kept.display();
    let git = "echo 'git version 2.47.3'\n";
    let incus = format!(
        "case $* in\n\
         --version) echo '6.0.4' ;;\n\
         'info local:')\n\
         [ -e '{kept}/incus.socket' ] && [ -e '{kept}/unix.socket' ] || {{\n\
         echo \"Error: The incus daemon doesn't appear to be started (socket path: /var/lib/incus/unix.socket)\" >&2\n\
         exit 1\n\
         }}\n\
         echo 'api_status: stable' ;;\n\
         *) exit 1 ;;\n\
         esac\n"
    );
    let mkfs = "echo 'mkfs.btrfs, part of btrfs-progs v6.14'\n";
    if state.git {
        stand_in(bin, calls, "git", git);
    }
    if !matches!(state.incus, Incus::Missing | Incus::Purged) {
        stand_in(bin, calls, "incus", &incus);
    }
    if !matches!(state.incus, Incus::Missing | Incus::Alone | Incus::Purged) {
        stand_in(bin, calls, "mkfs.btrfs", mkfs);
    }
    if let Some(manager) = state.manager {
        let install = match manager {
            "apt-get" | "dnf" => "install -y",
            "zypper" => "--non-interactive install",
            _ => "-S --noconfirm",
        };
        let package = if manager == "apt-get" {
            "incus-base"
        } else {
            "incus"
        };
        let quiet = if manager == "apt-get" {
            "[ \"${DEBIAN_FRONTEND:-}\" = noninteractive ] || { echo 'debconf asks' >&2; exit 1; }\n"
        } else {
            ""
        };
        let body = format!(
            "case $* in\n\
             '{install} git')\n{quiet}{git}\
             ;;\n\
             '{install} {package} btrfs-progs')\n{quiet}{incus}{mkfs}\
             [ -e '{kept}/incus.socket' ] || touch '{kept}/incus.socket' '{kept}/unix.socket'\n\
             ;;\n\
             '{install} btrfs-progs')\n{quiet}{mkfs}\
             ;;\n\
             update) [ \"$(basename \"$0\")\" = apt-get ] ;;\n\
             *) echo 'Do you want to continue? [Y/n] Abort.' >&2; exit 1 ;;\n\
             esac\n",
            git = installs(bin, calls, "git", git),
            incus = installs(bin, calls, "incus", &incus),
            mkfs = installs(bin, calls, "mkfs.btrfs", mkfs)
        );
        stand_in(bin, calls, manager, &body);
    }
}

/// `body` that puts the stand-in `name`, which logs its call at `calls` and then runs `program`,
/// in `bin`, as a package manager puts a program it installs.
fn installs(bin: &Path, calls: &Path, name: &str, program: &str) -> String {
    format!(
        "cat >'{installed}.'$$ <<'EOF'\n\
         {text}EOF\n\
         chmod 755 '{installed}.'$$ && mv '{installed}.'$$ '{installed}'\n",
        installed = bin.join(name).display(),
        text = logging(calls, program)
    )
}
