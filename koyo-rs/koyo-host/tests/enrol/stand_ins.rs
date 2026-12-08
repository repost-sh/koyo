//! The programs a host's script calls, as the tests' host has them: each a `sh` script first on
//! the `PATH`, writing its words to the host's log of calls and answering as the host's state
//! says, and after them the system's own, less git and the package managers the script knows,
//! which the host has only as its state says. The release's image, the app inside the image,
//! and the programs a version of Koyo holds are made here too.

use std::path::Path;

use koyo_host::remote::UNTIL_LOGOUT;

/// The package managers the script installs git with.
const MANAGERS: [&str; 4] = ["apt-get", "dnf", "zypper", "pacman"];
/// The folders the system's own programs are in, in the order a `PATH` has them.
const SYSTEM: [&str; 4] = ["/usr/bin", "/bin", "/usr/sbin", "/sbin"];

/// How the host is, as its stand-ins answer.
#[derive(Clone, Copy)]
pub struct State {
    pub system: &'static str,
    pub machine: &'static str,
    /// What `getconf GNU_LIBC_VERSION` says; `None` for a C library that isn't glibc.
    pub glibc: Option<&'static str>,
    /// Whether this user's systemd manager answers.
    pub systemd: bool,
    pub tailscale: bool,
    pub linger: Linger,
    /// Whether someone is logged in at a Mac's screen.
    pub screen: bool,
    pub git: Git,
    pub user: User,
}

/// git on the host.
#[derive(Clone, Copy)]
pub enum Git {
    Runs,
    /// None runs: on a Mac, Apple's developer tools aren't installed, without which its
    /// `/usr/bin/git` only asks for them. The package manager the host has, of [`MANAGERS`];
    /// none for a host with none of them.
    Missing { manager: Option<&'static str> },
}

/// Whom the script runs as.
#[derive(Clone, Copy)]
pub enum User {
    Root,
    /// The person's own account, which takes `sudo` for what only root may do.
    Person,
}

/// How this user's daemons may keep running once the user logs out.
#[derive(Clone, Copy)]
pub enum Linger {
    /// Lingering is on already.
    On,
    /// One may switch it on for oneself, as the policy service lets by default.
    Oneself,
    /// It takes `sudo`, which does what it's asked.
    Sudo,
    /// It takes `sudo`, which refuses whatever it's asked.
    Nobody,
}

impl State {
    pub const LINUX: State = State {
        system: "Linux",
        machine: "x86_64",
        glibc: Some("2.36"),
        systemd: true,
        tailscale: true,
        linger: Linger::Oneself,
        screen: true,
        git: Git::Runs,
        user: User::Person,
    };

    pub const MAC: State = State {
        system: "Darwin",
        machine: "arm64",
        ..State::LINUX
    };
}

fn executable(path: &Path, text: &str) {
    super::program::write(path, text);
}

/// `0` or `1`, as `sh` reads a stand-in's answer.
fn status(yes: bool) -> &'static str {
    if yes { "0" } else { "1" }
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

/// Writes the stand-ins into `bin` for a host in `state`, the log of calls at `calls`, the
/// release served from `release`, the image's app made from `app`, the shell under test run
/// as `sh`.
pub fn write(bin: &Path, state: State, calls: &Path, release: &Path, app: &Path, shell: &str) {
    executable(
        &bin.join("sh"),
        &format!("#!/bin/sh\nexec {shell} \"$@\"\n"),
    );
    probes(bin, state, calls);
    git(bin, state, calls);
    tools(bin, calls, release, app);
}

/// Links in `folder` to the system's own programs, each the first of its name in [`SYSTEM`], as
/// a `PATH` finds it, less git and the [`MANAGERS`], which the host has only as its state says.
pub fn system(folder: &Path) {
    std::fs::create_dir_all(folder).unwrap();
    for place in SYSTEM {
        for entry in std::fs::read_dir(place).unwrap() {
            let name = entry.unwrap().file_name();
            let link = folder.join(&name);
            let the_hosts = (name.to_str())
                .is_some_and(|name| name == "git" || MANAGERS.contains(&name));
            if !the_hosts && link.symlink_metadata().is_err() {
                std::os::unix::fs::symlink(Path::new(place).join(&name), link).unwrap();
            }
        }
    }
}

/// git as the host has it, and the package manager that installs it: git that runs, where the
/// host has it; on a Mac without developer tools, the `/usr/bin/git` that only asks for them;
/// and the manager, which on `install git` (`-S git` for pacman) puts the git that runs in
/// `bin`. The script runs as root where the host's `id -u` says 0.
fn git(bin: &Path, state: State, calls: &Path) {
    let runs = logging(calls, "echo 'git version 2.47.3'\n");
    match state.git {
        Git::Runs => executable(&bin.join("git"), &runs),
        Git::Missing { manager } => {
            if state.system == "Darwin" {
                stand_in(
                    bin,
                    calls,
                    "git",
                    "echo 'xcode-select: note: No developer tools were found, requesting \
                     install.' >&2\nexit 1\n",
                );
            }
            if let Some(manager) = manager {
                let installed = bin.join("git");
                let installs = format!(
                    "case $* in\n\
                     'install git' | '-S git')\n\
                     cat >'{installed}.'$$ <<'EOF'\n\
                     {runs}EOF\n\
                     chmod 755 '{installed}.'$$ && mv '{installed}.'$$ '{installed}' ;;\n\
                     esac\n",
                    installed = installed.display()
                );
                stand_in(bin, calls, manager, &installs);
            }
        }
    }
    if matches!(state.user, User::Root) {
        stand_in(
            bin,
            calls,
            "id",
            "[ \"$*\" = -u ] && { echo 0; exit 0; }\nexec /usr/bin/id \"$@\"\n",
        );
    }
}

/// The programs that say how the host is.
fn probes(bin: &Path, state: State, calls: &Path) {
    let stand_in = |name: &str, body: &str| stand_in(bin, calls, name, body);
    stand_in(
        "uname",
        &format!(
            "case $1 in -s) echo {} ;; -m) echo {} ;; -n) echo buildbox ;; esac\n",
            state.system, state.machine
        ),
    );
    stand_in(
        "getconf",
        &state.glibc.map_or("exit 1\n".to_owned(), |glibc| {
            format!("echo 'glibc {glibc}'\n")
        }),
    );
    stand_in(
        "systemctl",
        if state.systemd {
            "exit 0\n"
        } else {
            "echo 'Failed to connect to bus: No medium found' >&2\nexit 1\n"
        },
    );
    let (linux, mac) = if state.tailscale {
        (
            "3: tailscale0    inet6 fd7a:115c:a1e0::7b01:6f2c/128 scope global",
            "\tinet6 fd7a:115c:a1e0::7b01:6f2c prefixlen 48",
        )
    } else {
        (
            "2: eth0    inet6 fe80::1/64 scope link",
            "\tinet6 fe80::1%en0 prefixlen 64",
        )
    };
    stand_in(
        "ip",
        &format!("echo '1: lo    inet6 ::1/128 scope host'\necho '{linux}'\n"),
    );
    stand_in(
        "ifconfig",
        &format!("echo 'lo0: flags=8049<UP,LOOPBACK>'\necho '{mac}'\n"),
    );
    stand_in(
        "loginctl",
        &format!(
            "case $* in\n\
             'show-user '*) echo {} ;;\n\
             '--no-ask-password enable-linger') exit {} ;;\n\
             'enable-linger '*) exit 0 ;;\n\
             *) exit 1 ;;\n\
             esac\n",
            if matches!(state.linger, Linger::On) {
                "yes"
            } else {
                "no"
            },
            status(matches!(state.linger, Linger::On | Linger::Oneself))
        ),
    );
    stand_in(
        "sudo",
        if matches!(state.linger, Linger::Nobody) {
            "exit 1\n"
        } else {
            "exec \"$@\"\n"
        },
    );
    stand_in(
        "launchctl",
        &format!(
            "[ \"$1\" = print ] || exit 1\nexit {}\n",
            if state.screen { 0 } else { 113 }
        ),
    );
}

/// The programs that fetch and check the release and open its image.
fn tools(bin: &Path, calls: &Path, release: &Path, app: &Path) {
    let stand_in = |name: &str, body: &str| stand_in(bin, calls, name, body);
    stand_in(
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
    stand_in(
        "codesign",
        "for last; do :; done\n\
         if [ -d \"$last\" ]; then [ -f \"$last/Contents/_CodeSignature/CodeResources\" ] && exit 0\n\
         elif [ \"$(cat \"$last\")\" = 'signed koyo image' ]; then exit 0\n\
         fi\n\
         echo \"$last: a sealed resource is missing or invalid\" >&2\n\
         exit 1\n",
    );
    stand_in(
        "plutil",
        "sed -n \"s/^ *\\\"$2\\\": *\\\"\\{0,1\\}\\([0-9.]*\\).*/\\1/p\" \"$6\"\n",
    );
    stand_in(
        "hdiutil",
        &format!(
            "case $1 in\n\
             attach) while [ \"$1\" != -mountpoint ]; do shift; done\n\
             cp -R '{}' \"$2/Koyo.app\" ;;\n\
             detach) rm -rf \"$2\"/* ;;\n\
             esac\n",
            app.display()
        ),
    );
    stand_in("ditto", "cp -R \"$1\" \"$2\"\n");
}

/// A version of Koyo's two programs in `folder`: Koyo's, whose `install` puts its version in
/// place as the real one does, whose `remote on` says where it listens and, on a host where
/// `linger` says only an administrator can let the user linger, says so and exits
/// [`UNTIL_LOGOUT`], and whose `remote join` switches remote access on first when it's off and
/// says it joined, each call logged at `calls`; and the agent host's.
pub fn programs(folder: &Path, version: &str, calls: &Path, linger: Linger) {
    let until_logout = if matches!(linger, Linger::Sudo | Linger::Nobody) {
        format!(
            "echo \"Koyo can't keep running on buildbox after you log out. An administrator can \
             let it with: sudo loginctl enable-linger $(id -un)\" >&2; exit {UNTIL_LOGOUT}"
        )
    } else {
        ":".to_owned()
    };
    let koyo = format!(
        "#!/bin/sh\n\
         printf '%s\\n' \"koyo $*\" >>'{calls}'\n\
         on=\"$HOME/.koyo-remote-on\"\n\
         case $1 in\n\
         install)\n\
         here=$(cd \"$(dirname \"$0\")\" && pwd -P)\n\
         versions=$(dirname \"$here\")\n\
         [ \"$here\" = \"$versions/{version}\" ] || mv \"$here\" \"$versions/{version}\"\n\
         ln -sfn versions/{version} \"$(dirname \"$versions\")/current\"\n\
         echo 'Koyo {version} is installed.' ;;\n\
         remote)\n\
         if [ \"$2\" = on ] || [ ! -e \"$on\" ]; then\n\
         touch \"$on\"\n\
         echo 'On at 100.101.102.103.'\n\
         fi\n\
         case $2 in\n\
         on) {until_logout} ;;\n\
         *) echo 'Joined. 2 devices.' ;;\n\
         esac ;;\n\
         esac\n",
        calls = calls.display()
    );
    executable(&folder.join("koyo"), &koyo);
    executable(
        &folder.join("koyo-agent-host"),
        "#!/bin/sh\necho 'usage: koyo-agent-host' >&2\nexit 2\n",
    );
}

/// The Mac app as Koyo's identity signs it, at `bundle`, its program logging at `calls`.
pub fn app(bundle: &Path, calls: &Path) {
    let program = bundle.join("Contents/MacOS");
    programs(&program, "0.3.1", calls, Linger::On);
    let seal = bundle.join("Contents/_CodeSignature/CodeResources");
    std::fs::create_dir_all(seal.parent().unwrap()).unwrap();
    std::fs::write(seal, "sealed").unwrap();
}
