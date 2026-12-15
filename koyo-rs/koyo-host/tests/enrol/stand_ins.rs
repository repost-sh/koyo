//! The programs a server's script calls, as the tests' server has them: each a `sh` script first
//! on the `PATH`, writing its words to the server's log of calls and answering as the server's
//! state says, which they keep as files in the server's folder `kept`; and after them the
//! system's own, less git, Incus, btrfs-progs, the package managers and the firewalls the script
//! knows, which the server has only as its state says. The user `koyo`'s home is the server's
//! folder `k`, wherever the script asks for it. The programs a version of Koyo holds are made
//! here too.

use std::path::Path;

mod firewalls;
mod packages;

/// The package managers the script installs git, Incus and btrfs-progs with.
const MANAGERS: [&str; 4] = ["apt-get", "dnf", "zypper", "pacman"];
/// The programs of the firewalls the script lets Koyo's containers through.
const FIREWALLS: [&str; 3] = ["nft", "ufw", "firewall-cmd"];
/// The folders the system's own programs are in, in the order a `PATH` has them.
const SYSTEM: [&str; 4] = ["/usr/bin", "/bin", "/usr/sbin", "/sbin"];
/// The user `koyo`'s uid, as the server's user database has it.
pub const UID: u32 = 999;
/// The person's own account, the user SSH signs in as, by the name and uid the server's user
/// database gives it: the server's, never the account of whoever runs the tests, which may be
/// called `koyo`, as `script/linux` calls its user.
pub const PERSON: (&str, u32) = ("ada", 1000);
/// The server's own name, as `uname -n` says it and its gateway names it in the pool.
pub const NODE: &str = "buildbox.lan";

/// How the server is, as its stand-ins answer.
#[derive(Clone, Copy)]
pub struct State {
    pub system: &'static str,
    pub machine: &'static str,
    /// What `getconf GNU_LIBC_VERSION` says; `None` for a C library that isn't glibc.
    pub glibc: Option<&'static str>,
    /// Whether this user's systemd manager answers.
    pub systemd: bool,
    pub tailscale: bool,
    /// The package manager the server has, of [`MANAGERS`]; none for a server with none of them.
    pub manager: Option<&'static str>,
    pub git: bool,
    pub incus: Incus,
    pub user: User,
    pub koyo: Koyo,
    pub firewall: Firewall,
}

/// The firewall the server runs.
#[derive(Clone, Copy)]
pub enum Firewall {
    /// None.
    Absent,
    /// ufw, installed, and active or not.
    Ufw { active: bool },
    /// firewalld, running.
    Firewalld,
    /// The ruleset `nftables.service` loads, enabled: its chains as `nft list chains` lists them.
    Nftables(&'static str),
}

/// Incus on the server, and btrfs-progs, which Koyo's storage takes. Incus answers at its socket
/// where its socket's unit, `incus.socket`, runs and the socket file it listens at is there.
#[derive(Clone, Copy)]
pub enum Incus {
    /// Neither, and no unit of Incus's.
    Missing,
    /// Incus installed without btrfs-progs, lxcfs enabled but stopped; Incus answers.
    Alone,
    /// Both installed, lxcfs enabled but stopped, as installing Incus leaves it; Incus answers.
    Installed,
    /// Installed, and lxcfs runs.
    Running,
    /// As [`Incus::Running`], but Incus's socket unit is neither enabled nor running, as a system
    /// whose package starts nothing leaves it: nothing answers.
    Stopped,
    /// Neither, as a purge of Incus leaves them, but Incus's socket unit runs on: the socket file
    /// went with `/var/lib/incus`, and installing Incus again starts the unit, which runs already,
    /// so nothing answers until it restarts.
    Purged,
    /// As [`Incus::Running`], but its socket unit runs at no socket file, and Incus's daemon
    /// doesn't start: `systemctl` says so.
    Failing,
}

impl Incus {
    /// Whether Incus's socket unit runs, and whether the socket file it listens at is there.
    fn socket(self) -> (bool, bool) {
        match self {
            Incus::Missing | Incus::Stopped => (false, false),
            Incus::Alone | Incus::Installed | Incus::Running => (true, true),
            Incus::Purged | Incus::Failing => (true, false),
        }
    }
}

/// Whom the script runs as.
#[derive(Clone, Copy)]
pub enum User {
    Root,
    /// The person's own account, [`PERSON`], which takes `sudo` for what only root may do.
    Person,
    /// The person's own account, [`PERSON`], which `sudo` refuses whatever it's asked.
    Unprivileged,
    /// The user `koyo` itself, which `sudo` refuses as it does [`User::Unprivileged`].
    Koyo,
}

/// The user `koyo` before the script runs.
#[derive(Clone, Copy)]
pub enum Koyo {
    Missing,
    /// There, and nothing else of Koyo's: in no group but its own, no drop-in for its service
    /// manager, not lingering, its manager not running.
    Made,
    /// As [`Koyo::Made`], but its service manager runs.
    Running,
    /// As an earlier run of the script left it: in `incus-admin`, its manager's drop-in loaded,
    /// lingering, its manager running.
    Ready,
}

impl State {
    pub const LINUX: State = State {
        system: "Linux",
        machine: "x86_64",
        glibc: Some("2.36"),
        systemd: true,
        tailscale: true,
        manager: Some("apt-get"),
        git: true,
        incus: Incus::Installed,
        user: User::Person,
        koyo: Koyo::Missing,
        firewall: Firewall::Absent,
    };
}

fn executable(path: &Path, text: &str) {
    super::program::write(path, text);
}

/// A stand-in's program: it logs its call at `calls`, then runs `body`.
fn logging(calls: &Path, body: &str) -> String {
    let log = format!(
        "printf '%s\\n' \"$(basename \"$0\") $*\" >>'{}'\n",
        calls.display()
    );
    format!("#!/bin/sh\n{log}{body}")
}

/// Writes into `bin` a stand-in called `name` that logs its call at `calls`, then runs `body`.
fn stand_in(bin: &Path, calls: &Path, name: &str, body: &str) {
    executable(&bin.join(name), &logging(calls, body));
}

/// Writes the stand-ins into the server's folder `root` for a server in `state`, the shell
/// under test run as `sh`, and the server's state as `state` has it before the script runs.
pub fn write(root: &Path, state: State, shell: &str) {
    let bin = root.join("bin");
    let kept = root.join("kept");
    std::fs::create_dir_all(&kept).unwrap();
    if !matches!(state.koyo, Koyo::Missing) {
        std::fs::create_dir_all(root.join("k")).unwrap();
        std::fs::write(kept.join("koyo"), "").unwrap();
        std::fs::write(kept.join("groups"), "koyo").unwrap();
    }
    if matches!(state.koyo, Koyo::Running | Koyo::Ready) {
        std::fs::write(kept.join("manager"), "").unwrap();
    }
    if matches!(state.koyo, Koyo::Ready) {
        std::fs::write(kept.join("groups"), "koyo incus-admin").unwrap();
        std::fs::write(kept.join("drop-in"), "[Service]\nOOMScoreAdjust=-900\n").unwrap();
        std::fs::write(kept.join("loaded"), "-900\n").unwrap();
        std::fs::write(kept.join("linger"), "").unwrap();
    }
    if matches!(
        state.incus,
        Incus::Running | Incus::Stopped | Incus::Failing
    ) {
        std::fs::write(kept.join("lxcfs"), "").unwrap();
    }
    let (unit, socket) = state.incus.socket();
    if unit {
        std::fs::write(kept.join("incus.socket"), "").unwrap();
    }
    if socket {
        std::fs::write(kept.join("unix.socket"), "").unwrap();
    }
    executable(
        &bin.join("sh"),
        &format!("#!/bin/sh\nexec {shell} \"$@\"\n"),
    );
    probes(&bin, state, &root.join("calls"));
    packages::write(&bin, &kept, state, &root.join("calls"));
    users(root, state);
    services(root, state);
    firewalls::write(root, state);
    tools(&bin, &root.join("calls"), &root.join("release"));
}

/// Links in `folder` to the system's own programs, each the first of its name in [`SYSTEM`], as
/// a `PATH` finds it, less git, Incus, btrfs-progs' `mkfs.btrfs`, the [`MANAGERS`] and the
/// [`FIREWALLS`], which the server has only as its state says.
pub fn system(folder: &Path) {
    std::fs::create_dir_all(folder).unwrap();
    for place in SYSTEM {
        for entry in std::fs::read_dir(place).unwrap() {
            let name = entry.unwrap().file_name();
            let link = folder.join(&name);
            let the_servers = (name.to_str()).is_some_and(|name| {
                ["git", "incus", "mkfs.btrfs"].contains(&name)
                    || MANAGERS.contains(&name)
                    || FIREWALLS.contains(&name)
            });
            if !the_servers && link.symlink_metadata().is_err() {
                std::os::unix::fs::symlink(Path::new(place).join(&name), link).unwrap();
            }
        }
    }
}

/// The programs that say how the server is. Its own name, `uname -n`'s, is [`NODE`], not the name
/// the person gave it, `buildbox`, so what the script says of the server shows which it says.
fn probes(bin: &Path, state: State, calls: &Path) {
    let stand_in = |name: &str, body: &str| stand_in(bin, calls, name, body);
    stand_in(
        "uname",
        &format!(
            "case $1 in -s) echo {} ;; -m) echo {} ;; -n) echo {NODE} ;; esac\n",
            state.system, state.machine
        ),
    );
    stand_in(
        "getconf",
        &state.glibc.map_or("exit 1\n".to_owned(), |glibc| {
            format!("echo 'glibc {glibc}'\n")
        }),
    );
    let linux = if state.tailscale {
        "3: tailscale0    inet6 fd7a:115c:a1e0::7b01:6f2c/128 scope global"
    } else {
        "2: eth0    inet6 fe80::1/64 scope link"
    };
    stand_in(
        "ip",
        &format!("echo '1: lo    inet6 ::1/128 scope host'\necho '{linux}'\n"),
    );
}

/// Who the script runs as and may become, and the user database: `id`, `getent`, `useradd`,
/// `usermod`, `sudo` and `runuser`.
fn users(root: &Path, state: State) {
    let (bin, calls, kept) = (root.join("bin"), root.join("calls"), root.join("kept"));
    let stand_in = |name: &str, body: &str| stand_in(&bin, &calls, name, body);
    let kept = kept.display();
    let (uid, name) = match state.user {
        User::Root => (0, "root"),
        User::Person | User::Unprivileged => (PERSON.1, PERSON.0),
        User::Koyo => (UID, "koyo"),
    };
    stand_in(
        "id",
        &format!(
            "case $* in\n\
             -u) echo {uid} ;;\n\
             -un) echo {name} ;;\n\
             '-nG koyo') cat '{kept}/groups'; echo ;;\n\
             *) exit 1 ;;\n\
             esac\n"
        ),
    );
    stand_in(
        "getent",
        &format!(
            "[ \"$*\" = 'passwd koyo' ] && [ -e '{kept}/koyo' ] || exit 2\n\
             echo 'koyo:x:{UID}:{UID}::{}:/bin/bash'\n",
            root.join("k").display()
        ),
    );
    stand_in(
        "useradd",
        &format!(
            "mkdir '{}' && printf koyo >'{kept}/groups' && touch '{kept}/koyo'\n",
            root.join("k").display()
        ),
    );
    stand_in(
        "usermod",
        &format!(
            "[ \"$*\" = '-aG incus-admin koyo' ] && printf ' incus-admin' >>'{kept}/groups'\n"
        ),
    );
    stand_in(
        "sudo",
        if matches!(state.user, User::Root | User::Person) {
            "[ \"$1\" != -u ] || shift 2\nexec \"$@\"\n"
        } else {
            "exit 1\n"
        },
    );
    stand_in(
        "runuser",
        "[ \"$1 $2 $3\" = '-u koyo --' ] || exit 1\nshift 3\nexec \"$@\"\n",
    );
}

/// systemd, logind and the files the script writes as root, which `install` puts in place: the
/// drop-in for the user `koyo`'s service manager, which `systemctl daemon-reload` loads; Koyo's
/// unit for nftables and the program it runs, which `systemctl enable --now` runs as systemd
/// would; and Koyo's zone and policy for firewalld, which `firewall-cmd --reload` loads. Incus's
/// socket unit listens at its socket file once `systemctl enable --now` starts it, and once
/// `systemctl restart` restarts it with Incus's daemon, unless the daemon fails, as systemd says.
fn services(root: &Path, state: State) {
    let (bin, calls, kept) = (root.join("bin"), root.join("calls"), root.join("kept"));
    let stand_in = |name: &str, body: &str| stand_in(&bin, &calls, name, body);
    let kept = kept.display();
    let user_manager = if state.systemd {
        "exit 0"
    } else {
        "echo 'Failed to connect to bus: No medium found' >&2; exit 1"
    };
    let listens = format!("touch '{kept}/incus.socket' '{kept}/unix.socket'");
    let incus_restarts = if matches!(state.incus, Incus::Failing) {
        "echo 'Job for incus.service failed because the control process exited with error code.' >&2; exit 1"
            .to_owned()
    } else {
        listens.clone()
    };
    stand_in(
        "systemctl",
        &format!(
            "case $* in\n\
             '--user show-environment') {user_manager} ;;\n\
             'is-active --quiet user@{UID}.service') [ -e '{kept}/manager' ] ;;\n\
             'is-enabled --quiet lxcfs.service' | 'is-active --quiet lxcfs.service') [ -e '{kept}/lxcfs' ] ;;\n\
             'enable --now lxcfs.service') touch '{kept}/lxcfs' ;;\n\
             'is-enabled --quiet incus.socket' | 'is-active --quiet incus.socket') [ -e '{kept}/incus.socket' ] ;;\n\
             'enable --now incus.socket') {listens} ;;\n\
             'restart incus.socket incus.service') {incus_restarts} ;;\n\
             'show --property=OOMScoreAdjust --value user@{UID}.service') cat '{kept}/loaded' 2>/dev/null || echo 100 ;;\n\
             daemon-reload) [ ! -e '{kept}/drop-in' ] || sed -n 's/^OOMScoreAdjust=//p' '{kept}/drop-in' >'{kept}/loaded' ;;\n\
             'start user@{UID}.service' | 'restart user@{UID}.service') touch '{kept}/manager' ;;\n\
             'is-active --quiet firewalld.service') [ -e '{kept}/firewalld' ] ;;\n\
             'is-enabled --quiet nftables.service') [ -e '{kept}/nftables' ] ;;\n\
             'is-enabled --quiet koyo-nftables.service' | 'is-active --quiet koyo-nftables.service') [ -e '{kept}/koyo-nftables' ] ;;\n\
             'enable --now koyo-nftables.service') sh '{kept}/nftables-program' && touch '{kept}/koyo-nftables' ;;\n\
             *) exit 1 ;;\n\
             esac\n"
        ),
    );
    stand_in(
        "loginctl",
        &format!(
            "case $* in\n\
             'show-user koyo --property=Linger --value') [ -e '{kept}/linger' ] && echo yes ;;\n\
             'enable-linger koyo') touch '{kept}/linger' ;;\n\
             *) exit 1 ;;\n\
             esac\n"
        ),
    );
    stand_in(
        "install",
        &format!(
            "case $* in\n\
             '-D -m 644 /dev/stdin /etc/systemd/system/user@{UID}.service.d/koyo.conf') cat >'{kept}/drop-in' ;;\n\
             '-D -m 755 /dev/stdin /usr/local/lib/koyo/nftables') cat >'{kept}/nftables-program' ;;\n\
             '-D -m 644 /dev/stdin /etc/systemd/system/koyo-nftables.service') cat >'{kept}/nftables-unit' ;;\n\
             '-D -m 644 /dev/stdin /etc/firewalld/zones/koyo.xml') cat >'{kept}/firewalld-zone' ;;\n\
             '-D -m 644 /dev/stdin /etc/firewalld/policies/koyo-out.xml') cat >'{kept}/firewalld-policy' ;;\n\
             *) exit 1 ;;\n\
             esac\n"
        ),
    );
}

/// The program that fetches the release, from `release`.
fn tools(bin: &Path, calls: &Path, release: &Path) {
    stand_in(
        bin,
        calls,
        "curl",
        &format!(
            "case \" $* \" in *' --proto =https '*) ;; *) exit 1 ;; esac\n\
             while [ $# -gt 0 ]; do\n\
             case $1 in --url) url=$2 ;; --output) output=$2 ;; esac\n\
             shift\n\
             done\n\
             case $url in https://*) ;; *) exit 1 ;; esac\n\
             file='{}'/${{url##*/}}\n\
             [ -f \"$file\" ] || {{ echo 'curl: (22) The requested URL returned error: 404' >&2; exit 22; }}\n\
             cp \"$file\" \"$output\"\n",
            release.display()
        ),
    );
}

/// A version of Koyo's three programs in `folder`: Koyo's, whose `install` puts its build in its
/// folder `build` and in place as the real one does, whose `remote on` says where it listens, and
/// whose `remote join` switches remote access on first when it's off and says it joined, each call
/// logged at `calls`, remote access on kept in its user's home; the agent host's; and the Node of
/// the Editor's server, which says its version.
pub fn programs(folder: &Path, (version, build): (&str, &str), calls: &Path) {
    let koyo = format!(
        "#!/bin/sh\n\
         printf '%s\\n' \"koyo $*\" >>'{calls}'\n\
         on=\"$HOME/.koyo-remote-on\"\n\
         case $1 in\n\
         install)\n\
         here=$(cd \"$(dirname \"$0\")\" && pwd -P)\n\
         versions=$(dirname \"$here\")\n\
         [ \"$here\" = \"$versions/{build}\" ] || mv \"$here\" \"$versions/{build}\"\n\
         ln -sfn versions/{build} \"$(dirname \"$versions\")/current\"\n\
         echo 'Koyo {version} is installed.' ;;\n\
         remote)\n\
         if [ \"$2\" = on ] || [ ! -e \"$on\" ]; then\n\
         touch \"$on\"\n\
         echo 'On at 100.101.102.103.'\n\
         fi\n\
         [ \"$2\" = on ] || echo 'Joined. 2 devices.' ;;\n\
         esac\n",
        calls = calls.display()
    );
    executable(&folder.join("koyo"), &koyo);
    executable(
        &folder.join("koyo-agent-host"),
        "#!/bin/sh\necho 'usage: koyo-agent-host' >&2\nexit 2\n",
    );
    executable(&folder.join("editor-server/lib/node"), "#!/bin/sh\necho v22.20.0\n");
}
