//! A worktree's container made end to end (`docs/cloud.md` 3.5, 6.1, claims 5 and 7: `making`),
//! kept running (claim 12: `keeping`), its branches kept and its worktree removed (claim 8:
//! `removal`), a project's environment set up, followed and saved (4.2: `setup`), a worktree
//! moved into a container of its own from this Mac (3.6, claim 9: `moves_into`), and from one
//! server to another and back to its parked container (claim 10: `moves_round`, the two joined in
//! one pool by stand-in gateways: `gateway`), against a stand-in Incus that keeps what it's asked
//! to make and runs every exec for real here, as the test's user, its files this machine's
//! (`koyo_incus::testing::Model::here_answering`), so every container shares the test's one
//! folder: one repository, one home (design 7). This machine is up, so the wait for a container
//! to be up ends at once. A login shell starts through `setsid`, which macOS lacks, so these run
//! in Linux alone (`script/linux`).
//!
//! The server's kernel has 2 GiB, which the preparation finds too small, so it never reaches
//! the network check or the base's build, which need the network: the test makes Koyo's
//! projects, their profiles and the base itself, then says Cloud is ready. Stubs stand in for what
//! a real container has: `nix` in the home's profile, which prints `export FROM_FLAKE=1`, or, to
//! `nix eval`, the names of two packages, and the home's `.profile`, which loads Koyo's profile as
//! the base's `/etc/profile.d` hook does. Each
//! step the test watches waits at a gate of its own, a FIFO a stub reads a line from, so the
//! listing is read while that step is under way.
//!
//! Koyo's own program in a container is a stub too: `container exec` runs the program in the
//! folder it names, `watch` prints the folder it runs in, then each line written into its
//! container's watch gate, as Koyo's watcher would print a change, until the test's process
//! ends, and `splice` keeps what it's asked, then waits at the splice gate. On the server, its
//! `pipe` serves a fetch from this Mac's repository, as the connection of a move's fetch does, or,
//! in a pool, hands the fetch to the test to join (`gateway`). A stand-in agent host has no chats
//! to hold or hand over, and keeps the folders whose chats it's asked to forget.
#![cfg(target_os = "linux")]

mod gateway;
mod keeping;
mod making;
mod moves_into;
mod moves_round;
mod removal;
mod setup;

use std::fs;
use std::io::{BufRead as _, BufReader, Write as _};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use crossbeam_channel::Receiver;
use koyo_gateway_control::GatewayDir;
use koyo_incus::testing::{Container, Model, Program, Standin};
use koyo_incus::{Client, Config, Devices, Resources};
use koyo_place::Layout;
use koyo_workspace_control::{
    Client as Workspace, Cloud, Code, ContainerState, ContainerStep, Failure, FetchId, Head,
    Identity, Key, Notice, Readiness, Ref, Sending, Start, WorkspaceDir, Worktree,
};
use parking_lot::Mutex;
use serde_json::{Value, json};

use crate::agents::Agents;
use crate::cloud::base;
use crate::cloud::worktrees::Purpose;
use crate::cloud::environment::snapshot;
use crate::cloud::objects::{self, Profile};
use crate::cloud::prepare::{ENVIRONMENTS, WORKTREES};
use crate::cloud::run::UP;
use crate::cloud::tests::waits_for_up;
use crate::config::Own;
use crate::connection;
use crate::host::Host;
use crate::moves::base::{Sent, set_up};
use crate::service::{Reach, Service};
use crate::store::Store;
use crate::terminals::Terminals;

/// The server's name.
const SERVER: &str = "vmi3823688";
/// How long a step the test waits for may take.
const WAIT: Duration = Duration::from_secs(60);
/// What the ticked `.env` holds, which no command line may carry.
const SECRET: &str = "SECRET=tick-me-4471";
/// What the unticked `.env.production` holds, which never leaves this Mac.
const PRODUCTION: &str = "DATABASE=prod-never-9823";
/// The id of the project's key ([`key`]), which its worktrees' containers keep as `minted:<id>`.
const PROJECT_ID: &str = "01a25a00-0000-7000-8000-000000000001";

/// A server: the stand-in, its containers' layout, the service, and a client of it; and this Mac's
/// repository of the project, which sends the base.
struct Server {
    model: Arc<Model>,
    standin: Standin,
    root: PathBuf,
    layout: Layout,
    data: PathBuf,
    service: Arc<Service>,
    client: Workspace,
    notices: Receiver<Notice>,
    mac: PathBuf,
    dir: WorkspaceDir,
    /// The folders whose chats the agent host was asked to forget.
    forgotten: Arc<Mutex<Vec<String>>>,
}

fn git(dir: &Path, args: &[&str]) -> String {
    let ran = Command::new("git")
        .args(["-c", "user.name=Test", "-c", "user.email=test@example.com"])
        .args(["-c", "commit.gpgsign=false", "-c", "core.hooksPath=/dev/null"])
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap();
    assert!(ran.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&ran.stderr));
    String::from_utf8_lossy(&ran.stdout).into_owned()
}

/// The commit `name` names in the repository at `repository`; none when there's no such ref.
fn tip(repository: &Path, name: &str) -> Option<String> {
    let ran = Command::new("git")
        .args(["rev-parse", "--verify", "--quiet", name])
        .current_dir(repository)
        .output()
        .unwrap();
    ran.status.success().then(|| String::from_utf8_lossy(&ran.stdout).trim().to_owned())
}

fn folder(root: &Path, name: &str) -> String {
    let folder = root.join(name);
    fs::create_dir_all(&folder).unwrap();
    folder.into_os_string().into_string().unwrap()
}

fn script(path: &Path, text: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
    let ran = Command::new("chmod").arg("+x").arg(path).status().unwrap();
    assert!(ran.success());
}

fn stopped(snapshots: Vec<koyo_incus::testing::Snapshot>) -> Container {
    Container {
        status: "Stopped".to_owned(),
        profiles: vec!["koyo".to_owned()],
        config: Config::from([("boot.autostart".to_owned(), "false".to_owned())]),
        devices: Devices::new(),
        source: json!({ "type": "image", "alias": "debian/13" }),
        last_used_at: None,
        snapshots,
    }
}

impl Server {
    fn new(name: &str) -> Server {
        let model = Model::here_answering("6.0.4", Resources { cores: 2 }, |exec| {
            waits_for_up(&exec.argv).then(|| Program::exits(0))
        });
        let standin = Standin::model(name, &model).unwrap();
        let root = standin.socket.with_file_name("server");
        fs::create_dir(&root).unwrap();
        let root = fs::canonicalize(root).unwrap();
        let layout = Layout {
            work: folder(&root, "work"),
            home: folder(&root, "home"),
        };
        let data = PathBuf::from(folder(&root, "data"));
        let gates = folder(&root, "gates");
        let nix = Path::new(&layout.home).join(".nix-profile/bin/nix");
        let gate = format!("{gates}/\"$(basename \"$PWD\")\"-develop");
        let fail = root.join("fail-develop");
        script(&nix, &format!(
            "#!/bin/sh\nif [ \"$1\" = eval ]; then echo '[\"nodejs\",\"postgresql\"]'; exit 0; fi\nif [ -p {gate} ]; then read _ < {gate}; fi\nif [ -e {fail} ]; then exit 1; fi\necho 'export FROM_FLAKE=1'\n",
            fail = fail.display(),
        ));
        own_program(&root);
        fs::write(root.join("meminfo"), "MemTotal:        2097152 kB\n").unwrap();
        let forgotten = agent_host(&root.join("a.sock"));
        fs::write(Path::new(&layout.home).join(".profile"), ". \"$HOME/.koyo/profile\"\n").unwrap();
        let client = |project: &str| Client::new(&standin.socket, project);
        let profile = Profile { config: Config::new(), devices: Devices::new() };
        for project in [WORKTREES, ENVIRONMENTS] {
            objects::project(&client(project), &profile).unwrap();
        }
        let ready = koyo_incus::testing::Snapshot {
            name: base::SNAPSHOT.to_owned(),
            config: Config::from([("boot.autostart".to_owned(), "false".to_owned())]),
            devices: Devices::new(),
        };
        model.add_instance(ENVIRONMENTS, &base::name(), stopped(vec![ready]));

        let dir = WorkspaceDir::at(root.join("workspace"));
        fs::create_dir(dir.root()).unwrap();
        let service = start_service(&root, &dir, &standin, &layout);
        let (client, notices) = connect(&service);
        let mac = mac(&root, &gates);
        Server { model, standin, root, layout, data, service, client, notices, mac, dir, forgotten }
    }

    /// A new service on the same folder, as the server starts again, Cloud said ready once it
    /// has prepared, and a client of it.
    fn start_again(&mut self) {
        self.service = start_service(&self.root, &self.dir, &self.standin, &self.layout);
        (self.client, self.notices) = connect(&self.service);
    }

    /// Lets what waits at the gate `gate` go on, and waits for it to come to the gate first.
    fn pass(&self, gate: &str) {
        let gate = self.root.join("gates").join(gate);
        let (opened, open) = crossbeam_channel::bounded(1);
        std::thread::spawn(move || opened.send(fs::write(gate, "go\n")));
        open.recv_timeout(WAIT).expect("nothing came to the gate").unwrap();
    }

    /// The checkout of the worktree whose container is `name`.
    fn checkout(&self, name: &str) -> PathBuf {
        Path::new(&self.layout.work).join(name)
    }

    /// Writes `line` into the gate `gate`, once what reads it there opened it.
    fn tell(&self, gate: &str, line: &str) {
        let gate = self.root.join("gates").join(gate);
        let line = format!("{line}\n");
        let (told, telling) = crossbeam_channel::bounded(1);
        std::thread::spawn(move || told.send(fs::write(gate, line)));
        telling.recv_timeout(WAIT).expect("nothing read the gate").unwrap();
    }

    /// Lets the step `step` of the checkout `name` go on once it comes to its gate, on a thread
    /// of its own, as opening the gate waits for it.
    fn release(&self, name: &str, step: &str) {
        let gate = self.root.join("gates").join(format!("{name}-{step}"));
        std::thread::spawn(move || fs::write(gate, "go\n").unwrap());
    }

    /// Has `name`'s `step` wait at a gate of its own.
    fn gate(&self, name: &str, step: &str) {
        self.fifo(&format!("{name}-{step}"));
    }

    /// Makes the gate `gate`, which what comes to it waits at.
    fn fifo(&self, gate: &str) {
        let gate = self.root.join("gates").join(gate);
        assert!(Command::new("mkfifo").arg(&gate).status().unwrap().success());
    }

    /// Makes the worktree `called` of the project from `start`, read on this Mac, with `files`
    /// along, as the server does once this Mac sent them.
    fn create_from_mac(
        &self,
        called: &str,
        start: Start,
        files: &[&str],
    ) -> Result<(PathBuf, Worktree), Failure> {
        self.sent_from_mac(called.to_owned(), start, files, Purpose::Work)
    }

    /// Makes the worktree the project's environment is set up in from `base`, read on this Mac,
    /// with `files` along, as the server does once this Mac sent them (`worktrees.setUp`).
    fn set_up_from_mac(&self, base: Ref, files: &[&str]) -> Result<(PathBuf, Worktree), Failure> {
        let (called, start) = set_up(base);
        self.sent_from_mac(called, start, files, Purpose::Environment)
    }

    /// Makes the worktree `called` of the project from `start`, for `purpose`, read on this Mac,
    /// with `files` along, as the server does once this Mac sent them.
    fn sent_from_mac(
        &self,
        called: String,
        start: Start,
        files: &[&str],
        purpose: Purpose,
    ) -> Result<(PathBuf, Worktree), Failure> {
        let fetch = FetchId(crate::store::minted());
        let files: Vec<String> = files.iter().map(|file| (*file).to_owned()).collect();
        let mac = koyo_git::Repo::open(&koyo_git::Place::Here, &self.mac).unwrap();
        mac.carry_sent(&self.mac, &fetch.0, &files).unwrap();
        let sent = Sent {
            key: &key(),
            name: called,
            start,
            sending: Sending {
                name: "monorepo".to_owned(),
                origin: None,
                identity: Some(Identity {
                    name: "Ada".to_owned(),
                    email: "ada@example.com".to_owned(),
                }),
            },
            fetch: fetch.clone(),
            files: !files.is_empty(),
            purpose,
        };
        let words = ["upload-pack".as_ref(), self.mac.as_os_str()];
        let created = self.service.container_from_sent(sent, (Path::new("git"), &words));
        mac.forget_sent(&fetch.0).unwrap();
        created.map(|created| (created.project.path, created.worktree))
    }

    /// The worktree `id` of `project` as it's listed once `holds` holds of it, following the
    /// project's worktrees until then.
    fn until(&self, project: &Path, id: &Worktree, holds: impl Fn(&Worktree) -> bool) -> Worktree {
        let deadline = Instant::now() + WAIT;
        self.client.follow(project).unwrap();
        loop {
            let listed = self.client.worktrees(project).unwrap().worktrees;
            let found = listed.into_iter().find(|worktree| worktree.id == id.id);
            if let Some(found) = found.clone().filter(&holds) {
                return found;
            }
            let left = deadline.saturating_duration_since(Instant::now());
            assert!(!left.is_zero(), "{} never got there: {found:?}", id.id);
            drop(self.notices.recv_timeout(left));
        }
    }
}

/// The project's key: the one this Mac minted for it, as its repository has no remote, which
/// each host it comes to adopts.
fn key() -> Key {
    Key::Minted {
        id: PROJECT_ID.to_owned(),
    }
}

/// The service of `dir`, on the server laid out as `layout`, once its preparation has ended, and
/// Cloud said ready.
fn start_service(root: &Path, dir: &WorkspaceDir, standin: &Standin, layout: &Layout) -> Arc<Service> {
    let host = Host {
        name: SERVER.to_owned(),
        home: root.join("host-home"),
        shell: PathBuf::from("/bin/sh"),
        data_dir: root.join("data"),
        waits_for_login: false,
    };
    let reach = Reach {
        terminals: Terminals::new(root.join("t.sock"), "1.0.0".into()),
        agents: Agents::new(root.join("a.sock"), "1.0.0".into()),
        gateway: GatewayDir::at(root.join("gateway")),
        incus: standin.socket.clone(),
        meminfo: root.join("meminfo"),
        layout: layout.clone(),
        own: Own {
            program: root.join("install").join("current").join("koyo"),
            words: Vec::new(),
        },
    };
    let service = Service::new("1.0.0".into(), host, Store::load(dir).unwrap(), reach).unwrap();
    let (client, notices) = connect(&service);
    let mut cloud = client.follow_cloud().unwrap();
    let deadline = Instant::now() + WAIT;
    while matches!(cloud.readiness, Readiness::Preparing { .. }) {
        if let Notice::Cloud(now) = notices.recv_deadline(deadline).unwrap() {
            cloud = now;
        }
    }
    let ready = Cloud {
        readiness: Readiness::Ready,
        ..cloud
    };
    service.say_cloud(&ready, false);
    service
}

/// A client of `service`, each connection served in this process, and its notices.
fn connect(service: &Arc<Service>) -> (Workspace, Receiver<Notice>) {
    static NEXT: AtomicU64 = AtomicU64::new(100);
    let serving = Arc::clone(service);
    let client = Workspace::over(
        move || {
            let (client, served) = UnixStream::pair()?;
            connection::spawn(&serving, served, NEXT.fetch_add(1, Ordering::Relaxed))?;
            Ok(client)
        },
        "1.0.0",
    );
    let notices = client.subscribe();
    (client, notices)
}

/// This Mac's repository of the project: its `.koyo/`, whose `install` and `start` each wait at
/// their gate, and its ignored `.env` and `.env.production`.
fn mac(root: &Path, gates: &str) -> PathBuf {
    let mac = PathBuf::from(folder(root, "mac"));
    git(&mac, &["init", "--quiet", "-b", "main"]);
    let gate = |step: &str| format!("{gates}/\"$(basename \"$PWD\")\"-{step}");
    let yml = format!(
        "install: |\n  echo \"installing $(basename \"$PWD\")\"\n  echo \"$FROM_FLAKE\" > installed\n  if [ -p {install} ]; then read _ < {install}; fi\n  if [ -e {fail}-\"$(basename \"$PWD\")\" ]; then exit 1; fi\nstart: |\n  if [ -p {start} ]; then read _ < {start}; fi\n  if [ -e {failed}-\"$(basename \"$PWD\")\" ]; then exit 1; fi\n  echo started >> started\n",
        install = gate("install"),
        start = gate("start"),
        fail = root.join("fail-install").display(),
        failed = root.join("fail-start").display(),
    );
    fs::create_dir(mac.join(".koyo")).unwrap();
    fs::write(mac.join(".koyo/koyo.yml"), yml).unwrap();
    fs::write(mac.join(".koyo/flake.nix"), "{ outputs = _: { }; }\n").unwrap();
    fs::write(mac.join(".gitignore"), ".env*\ninstalled\nstarted\n").unwrap();
    git(&mac, &["add", "."]);
    git(&mac, &["commit", "--quiet", "-m", "first"]);
    fs::write(mac.join(".env"), format!("{SECRET}\n")).unwrap();
    fs::write(mac.join(".env.production"), format!("{PRODUCTION}\n")).unwrap();
    mac
}

/// A new branch named after the worktree, from `main`.
fn from_main() -> Start {
    Start::NewBranch {
        base: Ref::Local {
            branch: "main".into(),
        },
        prefix: None,
    }
}

fn working(step: ContainerStep) -> impl Fn(&Worktree) -> bool {
    move |worktree| worktree.container == Some(ContainerState::Working { step })
}

fn running(worktree: &Worktree) -> bool {
    worktree.container == Some(ContainerState::Running)
}

/// Koyo's own program, as a container runs it, in the install folder `root` shares: `container
/// exec`, `watch` and `splice`; and as the server runs it, `pipe`, as the module's documentation
/// says.
fn own_program(root: &Path) {
    let root = root.display();
    script(Path::new(&format!("{root}/install/current/koyo")), &format!(r#"#!/bin/bash
case "$1" in
container)
  shift 2
  [ "$1" = --plain ] && shift
  [ "$1" = --cwd ] && {{ cd "$2" || exit 1; shift 2; }}
  [ "$1" = -- ] && shift
  exec "$@";;
watch)
  echo "$PWD"
  gate="{root}/gates/$(basename "$PWD")-watch"
  [ -p "$gate" ] || mkfifo "$gate" 2>/dev/null
  exec 3<>"$gate"
  while kill -0 "$PPID" 2>/dev/null; do
    if read -t 1 -r line <&3; then echo "$line"; fi
  done;;
pipe)
  [ -p "{root}/gates/pipe" ] || exec git upload-pack "{root}/mac"
  pipe="{root}/pipes/$3"
  mkdir -p "$pipe" && mkfifo "$pipe/up" "$pipe/down" || exit 1
  echo "$2 $3 $GIT_PROTOCOL" > "{root}/gates/pipe"
  exec 3<&0
  cat <&3 > "$pipe/up" &
  exec cat "$pipe/down";;
splice)
  value=$(cat)
  printf '%s %s\n' "$2" "$value" >> "{root}/splices"
  if [ -p "{root}/gates/splice" ]; then read _ < "{root}/gates/splice"; fi;;
esac
"#));
}

/// A stand-in agent host on `socket`: it answers a hello, and each folder whose chats it's asked
/// to forget, which it keeps.
fn agent_host(socket: &Path) -> Arc<Mutex<Vec<String>>> {
    let listener = UnixListener::bind(socket).unwrap();
    let forgotten = Arc::new(Mutex::new(Vec::new()));
    let keeping = Arc::clone(&forgotten);
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let keeping = Arc::clone(&keeping);
            std::thread::spawn(move || answer_agents(&stream, &keeping));
        }
    });
    forgotten
}

fn answer_agents(stream: &UnixStream, forgotten: &Mutex<Vec<String>>) {
    use koyo_agent_wire::protocol::wire::{HOST_VERSION, PROTOCOL};
    let mut answers = stream.try_clone().unwrap();
    for line in BufReader::new(stream).lines() {
        let Ok(line) = line else {
            return;
        };
        let asked: Value = serde_json::from_str(&line).unwrap();
        let result = match asked["method"].as_str() {
            Some("hello") => json!({
                "protocol": PROTOCOL, "release": "1.0.0", "version": HOST_VERSION, "pid": 1,
                "busy": false,
            }),
            Some("move.chats") => json!({ "chats": [] }),
            Some("move.hold") => json!({ "held": true }),
            Some("move.handOver") => json!({ "piece": null }),
            Some("move.release") => json!({}),
            Some("move.forget") => {
                forgotten.lock().push(asked["params"]["cwd"].as_str().unwrap().to_owned());
                json!({})
            }
            method => panic!("the agent host wasn't to be asked {method:?}"),
        };
        writeln!(answers, "{}", json!({ "id": asked["id"], "result": result })).unwrap();
    }
}
