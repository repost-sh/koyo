//! A worktree's container made end to end (`docs/cloud.md` 3.5, 6.1, claims 5 and 7: `making`),
//! kept running (claim 12: `keeping`), its processes each run in a terminal of its own (3.5:
//! `processes`, against a stand-in terminal daemon: `terminal_daemon`), its branches kept and its worktree removed (claim 8: `removal`), a project's
//! environment set up, followed and saved (4.2: `setup`), a worktree moved into a container of
//! its own from this Mac (3.6, claim 9: `moves_into`), and from one server to another and back to
//! its parked container (claim 10: `moves_round`, the two joined in one pool by stand-in
//! gateways: `gateway`), against a stand-in Incus that keeps what it's asked to make and runs
//! every exec for real here, as the test's user, its files this machine's
//! (`koyo_incus::testing::Model::here_answering`), so every container shares the test's one
//! folder: one repository, one home (design 7). This machine is up, so the wait for a container
//! to be up ends at once. A login shell starts through `setsid`, which macOS lacks, so these run
//! in Linux alone (`script/linux`).
//!
//! The server's kernel has 2 GiB, which the preparation finds too small, so it never reaches
//! the network check or the base's build, which need the network: the test makes Koyo's
//! projects, their profiles and the base itself, then says Cloud is ready. Stubs stand in for what
//! a real container has: `nix` in the home's profile, which prints `export FROM_FLAKE=1`, saying
//! on its log as Nix's JSON does that it's copied 1 of 4 paths, then all 4, or, to `nix eval`,
//! the name and version of two packages; `docker`, on the login shell's `PATH` as the
//! base's is on every one's, whose `compose … up` says on its log as Compose's JSON does that
//! it's pulled 1,279,187 of a layer's 1,785,759 bytes, then notes `services` where `start` notes
//! `started`, or fails while the test says so, and whose `compose … config` prints a project of
//! one service (`stubs::docker`); and the home's `.profile`, which loads Koyo's profile as the base's
//! `/etc/profile.d` hook does. Each
//! step the test watches waits at a gate of its own, a FIFO a stub reads a line from, so the
//! listing is read while that step is under way. Koyo's own program in a container, an agent
//! host and what a container's own system answers are stubs too (`stubs`), but for the program's
//! reader of a checkout's environment, which is the reader itself, run in the test's process.
#![cfg(target_os = "linux")]

mod gateway;
mod keeping;
mod making;
mod moves_into;
mod moves_round;
mod processes;
mod removal;
mod setup;
mod stubs;
mod terminal_daemon;

use std::fs;
use std::io::BufReader;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use crossbeam_channel::Receiver;
use koyo_gateway_control::GatewayDir;
use koyo_incus::testing::{Container, Model, Standin};
use koyo_incus::{Client, Config, Devices, Resources};
use koyo_place::Layout;
use koyo_workspace_control::{
    Client as Workspace, Cloud, Code, ContainerFailure, ContainerState, ContainerStep, Count,
    Failure, FetchId, Head, Identity, Key, Notice, ProjectPart, Readiness, Ref, Sending, Start,
    WorkspaceDir, Worktree,
};
use parking_lot::Mutex;
use serde_json::{Value, json};

use crate::agents::Agents;
use crate::cloud::base;
use crate::cloud::worktrees::Purpose;
use crate::cloud::environment::snapshot;
use crate::cloud::objects::{self, Profile};
use crate::cloud::prepare::{ENVIRONMENTS, WORKTREES};
use crate::cloud::tests::waits_for_up;
use crate::config::Own;
use crate::connection;
use crate::host::Host;
use crate::moves::base::{Sent, set_up};
use crate::service::{Reach, Service};
use crate::store::Store;
use crate::terminals::Terminals;
use stubs::{Reads, agent_host, docker, guest, own_program, reader};

/// The server's name.
const SERVER: &str = "vmi3823688";
/// How long a step the test waits for may take.
const WAIT: Duration = Duration::from_secs(60);
/// What the ticked `.env` holds, which no command line may carry.
const SECRET: &str = "SECRET=tick-me-4471";
/// What the unticked `.env.production` holds, which never leaves this Mac.
const PRODUCTION: &str = "DATABASE=prod-never-9823";
/// What the stub of `nix print-dev-env` says on its log, as `--log-format internal-json` does,
/// before its gate: it's to copy 4 paths, and has copied 1, which nothing counts.
const NIX_COUNTING: &str = r#"echo '@nix {"action":"start","id":1,"level":0,"type":102,"text":""}' >&2
echo '@nix {"action":"result","id":1,"type":106,"fields":[103,4]}' >&2
echo '@nix {"action":"start","id":2,"level":4,"type":103,"text":""}' >&2
echo '@nix {"action":"result","id":2,"type":105,"fields":[1,4,1,0]}' >&2
"#;
/// What the stub of `docker compose up` says it's pulled before its gate comes to
/// (`stubs::COMPOSE_PULLING`).
const PULLED: Count = Count { done: 1_279_187, of: 1_785_759 };

/// The lock of this Mac's flake: nixpkgs at `nixos-26.11`.
const FLAKE_LOCK: &str = r#"{"nodes": {"nixpkgs": {"locked": {"owner": "NixOS", "repo": "nixpkgs",
"rev": "0d3b", "type": "github"}, "original": {"owner": "NixOS", "ref": "nixos-26.11",
"repo": "nixpkgs", "type": "github"}}, "root": {"inputs": {"nixpkgs": "nixpkgs"}}},
"root": "root", "version": 7}"#;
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
        let readers = Arc::new(OnceLock::<Reads>::new());
        let answering = Arc::clone(&readers);
        let model = Model::here_answering("6.0.4", Resources { cores: 2 }, move |model, exec| {
            guest(model, exec).or_else(|| answering.get().and_then(|reads| reader(exec, reads)))
        });
        let standin = Standin::model(name, &model).unwrap();
        let root = standin.socket.with_file_name("server");
        fs::create_dir(&root).unwrap();
        let root = fs::canonicalize(root).unwrap();
        let layout = Layout {
            work: folder(&root, "work"),
            home: folder(&root, "home"),
            doors: None,
        };
        let program = root.join("install").join("current").join("koyo");
        let kept = PathBuf::from(folder(&root, "reads"));
        let program = program.display().to_string();
        let home = PathBuf::from(&layout.home);
        assert!(readers.set(Reads { program, home, kept }).is_ok());
        let data = PathBuf::from(folder(&root, "data"));
        let gates = folder(&root, "gates");
        let nix = Path::new(&layout.home).join(".nix-profile/bin/nix");
        let gate = format!("{gates}/\"$(basename \"$PWD\")\"-develop");
        let fail = root.join("fail-develop");
        script(&nix, &format!(
            "#!/bin/sh\nif [ \"$1\" = eval ]; then echo '[{{\"name\":\"nodejs\",\"version\":\"22.11.0\"}},{{\"name\":\"postgresql\",\"version\":null}}]'; exit 0; fi\n{counting}if [ -p {gate} ]; then read _ < {gate}; fi\nif [ -e {fail} ]; then sed 's/.*/@nix {{\"action\":\"msg\",\"level\":0,\"msg\":\"&\"}}/' {fail} >&2; exit 1; fi\necho '@nix {{\"action\":\"result\",\"id\":2,\"type\":105,\"fields\":[4,4,0,0]}}' >&2\necho 'export FROM_FLAKE=1'\n",
            fail = fail.display(),
            counting = NIX_COUNTING,
        ));
        own_program(&root);
        fs::write(root.join("meminfo"), "MemTotal:        2097152 kB\n").unwrap();
        let forgotten = agent_host(&root.join("a.sock"));
        docker(&root);
        let bin = root.join("bin");
        let profile =
            format!("export PATH=\"{}:$PATH\"\n. \"$HOME/.koyo/profile\"\n", bin.display());
        fs::write(Path::new(&layout.home).join(".profile"), profile).unwrap();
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

    /// Holds what comes to the gate `gate` there, once it has come: it goes on once what's
    /// returned is dropped.
    fn hold(&self, gate: &str) -> fs::File {
        let gate = self.root.join("gates").join(gate);
        let (opened, open) = crossbeam_channel::bounded(1);
        std::thread::spawn(move || opened.send(fs::OpenOptions::new().write(true).open(gate)));
        open.recv_timeout(WAIT).expect("nothing came to the gate").unwrap()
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
                identity: crate::wire::identity(&mac),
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

/// This Mac's repository of the project, where Ada commits: its compose file and pnpm's
/// lockfile; its `.koyo/`, whose services are the compose file's, whose `install` and `start`
/// each wait at their gate, and whose flake's lock pins `nixos-26.11`; and its ignored `.env`
/// and `.env.production`.
fn mac(root: &Path, gates: &str) -> PathBuf {
    let mac = PathBuf::from(folder(root, "mac"));
    git(&mac, &["init", "--quiet", "-b", "main"]);
    git(&mac, &["config", "user.name", "Ada"]);
    git(&mac, &["config", "user.email", "ada@example.com"]);
    let gate = |step: &str| format!("{gates}/\"$(basename \"$PWD\")\"-{step}");
    let yml = format!(
        "services:\n  - compose.yml\ninstall: |\n  echo \"installing $(basename \"$PWD\")\"\n  echo \"$FROM_FLAKE\" > installed\n  if [ -p {install} ]; then read _ < {install}; fi\n  if [ -e {fail}-\"$(basename \"$PWD\")\" ]; then exit 1; fi\nstart: |\n  if [ -p {start} ]; then read _ < {start}; fi\n  if [ -e {failed}-\"$(basename \"$PWD\")\" ]; then exit 1; fi\n  echo started >> started\n",
        install = gate("install"),
        start = gate("start"),
        fail = root.join("fail-install").display(),
        failed = root.join("fail-start").display(),
    );
    fs::create_dir(mac.join(".koyo")).unwrap();
    fs::write(mac.join(".koyo/koyo.yml"), yml).unwrap();
    fs::write(mac.join(".koyo/flake.nix"), "{ outputs = _: { }; }\n").unwrap();
    fs::write(mac.join(".koyo/flake.lock"), FLAKE_LOCK).unwrap();
    fs::write(mac.join("compose.yml"), "services:\n  db:\n    image: postgres:16\n").unwrap();
    fs::write(mac.join("pnpm-lock.yaml"), "lockfileVersion: '9.0'\n").unwrap();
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
    move |worktree| {
        matches!(worktree.container, Some(ContainerState::Working { step: at, .. }) if at == step)
    }
}

/// Whether a worktree's container is made at `step`, the tool at work having counted `count`,
/// what its stub says it has before its gate: Compose's [`PULLED`].
fn counted(step: ContainerStep, count: Count) -> impl Fn(&Worktree) -> bool {
    move |worktree| match worktree.container {
        Some(ContainerState::Working { step: at, pace }) => {
            at == step && pace.count == Some(count)
        }
        _ => false,
    }
}

/// A container whose `step` failed by the project's part `part`, which ended as `detail` says.
fn failed_by(step: ContainerStep, part: ProjectPart, detail: &str) -> Option<ContainerState> {
    let detail = detail.to_owned();
    let failure = ContainerFailure::Project { part, detail };
    Some(ContainerState::Failed { step, failure })
}

/// A container whose `step` failed in Koyo's own work, as `why` says.
fn failed_in_koyo(step: ContainerStep, why: &str) -> Option<ContainerState> {
    let why = why.to_owned();
    let failure = ContainerFailure::Koyo { why };
    Some(ContainerState::Failed { step, failure })
}

fn running(worktree: &Worktree) -> bool {
    worktree.container == Some(ContainerState::Running)
}
