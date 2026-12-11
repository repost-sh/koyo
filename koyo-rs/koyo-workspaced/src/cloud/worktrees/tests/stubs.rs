//! What stands in for what a real container and server have. Koyo's own program in a
//! container ([`own_program`]): `container exec` runs the program in the folder it names, `watch`
//! prints the folder it runs in, then each line written into its container's watch gate, as
//! Koyo's watcher would print a change, until the test's process ends, and `splice` keeps what
//! it's asked, then waits at the splice gate. On the server, its `pipe` serves a fetch from this
//! Mac's repository, as the connection of a move's fetch does, or, in a pool, hands the fetch to
//! the test to join (`gateway`). A stand-in agent host has no chats to hold or hand over, and
//! keeps the folders whose chats it's asked to forget ([`agent_host`]). A stand-in terminal
//! daemon, which a test that runs processes starts, keeps each terminal it's asked to open, and
//! by whom, and runs no program ([`terminal_daemon`]). Docker's CLI in a
//! container ([`docker`]): `compose … up` notes `services` in the folder it's run in, as `start`
//! notes `started`, or fails, saying so, while the test has left a `fail-services-<folder>` file;
//! `compose … config` prints a project of the one service `db`. A container's own system
//! answers what this machine can't ([`guest`]): this machine is up, so the wait for a container
//! to be up ends at once, once its system said it runs, and asked to say its system runs, a
//! container says so at once, or, held, fails the ask. Koyo's own program's reader of a
//! checkout's environment is the reader itself, run in this process ([`reader`]).

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{BufRead as _, BufReader, Read as _, Write as _};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use koyo_incus::testing::{Exec, Model, Program};
use koyo_term_control::{
    Account, Actor, ClientKind, Control, Decoder, Handle, Message, NameFrom, Naming, OpenRequest,
    Outcome, PROTOCOL, Place, Request, RequestBody, Response, ResponseBody, Selector, Size,
    Status, TerminalRecord, Welcome,
};
use parking_lot::Mutex;
use serde_json::{Value, json};

use super::script;
use crate::cloud::environment::reader::{self, READ};
use crate::cloud::tests::{offline, said_it_runs, waits_for_up};

/// Where the reader of a checkout's environment runs, as [`reader`] runs it: Koyo's program in
/// a container, `koyo`'s home there, and the folder what it printed is kept in.
pub(super) struct Reads {
    pub program: String,
    pub home: PathBuf,
    pub kept: PathBuf,
}

/// Koyo's own program's reader of a checkout's environment, `exec` when it runs it as `reads`
/// says: the reader itself, run in this process, what it printed then printed by the exec once
/// its first step has run, as the program prints it there, and what it failed with said, as the
/// program fails.
pub(super) fn reader(exec: &Exec, reads: &Reads) -> Option<Program> {
    static KEPT: AtomicU64 = AtomicU64::new(0);
    let at = exec.argv.iter().position(|word| *word == reads.program)?;
    let [read, checkout, repository] = &exec.argv[at + 1..] else {
        return None;
    };
    if read != READ {
        return None;
    }
    let mut printed = Vec::new();
    let place = (Path::new(checkout), Path::new(repository), reads.home.as_path());
    let ran = reader::read(place, &mut |written| {
        printed.extend(serde_json::to_vec(written).unwrap());
        printed.push(b'\n');
        Ok(())
    });
    let kept = reads.kept.join(KEPT.fetch_add(1, Ordering::Relaxed).to_string());
    fs::write(&kept, printed).unwrap();
    let kept = kept.display().to_string();
    let mut argv = exec.argv[..at].to_vec();
    match ran {
        Ok(()) => argv.extend(["cat".to_owned(), kept]),
        Err(why) => argv.extend(["sh", "-c", r#"cat "$0"; echo "$1" >&2; exit 1"#, &kept, &why]
            .map(str::to_owned)),
    }
    Some(Program::Real {
        argv,
        environment: exec.environment.clone(),
        cwd: PathBuf::from(&exec.cwd),
    })
}

/// Whether `argv` asks a container's systemd to have its system say it runs again.
pub(super) fn asks_to_say_ready(argv: &[String]) -> bool {
    argv == ["systemctl", "start", "--no-block", "koyo-ready.service"]
}

/// What a container's own system answers that this machine can't: the wait for it to be up
/// passes once its system said it runs, and fails before ([`offline`]); and asked to say it runs
/// again, it says so ([`Model::say_ready`]), but for one the test holds, as a system still
/// starting, which can't take the ask: `systemctl` fails.
pub(super) fn guest(model: &Model, exec: &Exec) -> Option<Program> {
    if asks_to_say_ready(&exec.argv) {
        model.say_ready(&exec.project, &exec.instance);
        return Some(Program::exits(i32::from(!said_it_runs(model, exec))));
    }
    (waits_for_up(&exec.argv)).then(|| {
        if said_it_runs(model, exec) { Program::exits(0) } else { offline() }
    })
}

/// Koyo's own program, as a container runs it, in the install folder `root` shares: `container
/// exec`, `watch` and `splice`; and as the server runs it, `pipe`, as the module's documentation
/// says.
pub(super) fn own_program(root: &Path) {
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

/// Docker's CLI, as a container's login shell finds it, in `root`'s `bin`, as the module's
/// documentation says.
pub(super) fn docker(root: &Path) {
    let root = root.display();
    script(Path::new(&format!("{root}/bin/docker")), &format!(r#"#!/bin/sh
case " $* " in
*" config "*)
  port='{{"mode":"ingress","target":5432,"published":"5432","protocol":"tcp"}}'
  db="{{\"image\":\"postgres:16\",\"ports\":[$port]}}"
  echo "{{\"name\":\"monorepo\",\"services\":{{\"db\":$db}}}}";;
*" up "*)
  if [ -e "{root}/fail-services-$(basename "$PWD")" ]; then
    echo "Error response from daemon: pull access denied for postgres" >&2
    exit 1
  fi
  echo services >> started;;
esac
"#));
}

/// A stand-in agent host on `socket`: it answers a hello, and each folder whose chats it's asked
/// to forget, which it keeps.
pub(super) fn agent_host(socket: &Path) -> Arc<Mutex<Vec<String>>> {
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

/// What a stand-in terminal daemon was asked to open, in order, each beside the kind of client
/// that asked.
pub(super) type Opened = Arc<Mutex<Vec<(ClientKind, OpenRequest)>>>;

/// A stand-in terminal daemon on `socket`: it welcomes a client, and keeps each open it's asked,
/// answering that it opened the terminal, or found it, once one by its name was opened at the
/// same place.
pub(super) fn terminal_daemon(socket: &Path) -> Opened {
    let listener = UnixListener::bind(socket).unwrap();
    let opened = Opened::default();
    let keeping = Arc::clone(&opened);
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let keeping = Arc::clone(&keeping);
            std::thread::spawn(move || answer_terminals(stream, &keeping));
        }
    });
    opened
}

fn answer_terminals(mut stream: UnixStream, opened: &Mutex<Vec<(ClientKind, OpenRequest)>>) {
    let mut decoder = Decoder::new();
    let mut buffer = vec![0u8; 64 * 1024];
    let mut kind = None;
    loop {
        while let Some(frame) = decoder.next_frame().unwrap() {
            let answer = match Message::decode(frame).unwrap() {
                Message::Hello(hello) => {
                    kind = Some(hello.client.kind);
                    Message::Welcome(Welcome {
                        protocol: PROTOCOL,
                        release: "1.0.0".into(),
                        daemon_version: "1".into(),
                        client_id: 1,
                        actor: Actor::system(),
                        features: Vec::new(),
                    })
                }
                Message::Request(Request {
                    req,
                    body: RequestBody::Open(open),
                }) => {
                    let mut opened = opened.lock();
                    let same = |(_, was): &(ClientKind, OpenRequest)| {
                        was.place == open.place && was.name == open.name
                    };
                    let existed = opened.iter().any(same);
                    opened.push((kind.unwrap(), open.clone()));
                    let terminal = Box::new(record(&open));
                    let outcome = Outcome::Ok(ResponseBody::Opened { terminal, existed });
                    Message::Response(Response { req, outcome })
                }
                other => panic!("the terminal daemon wasn't to be sent {other:?}"),
            };
            let mut out = Vec::new();
            answer.encode(&mut out).unwrap();
            if stream.write_all(&out).is_err() {
                return;
            }
        }
        match stream.read(&mut buffer) {
            Ok(0) | Err(_) => return,
            Ok(read) => decoder.feed(&buffer[..read]),
        }
    }
}

/// The terminal `open` asks for, as the stand-in says it opened it.
fn record(open: &OpenRequest) -> TerminalRecord {
    let Place::Worktree {
        selector: Selector::Path(cwd),
        ..
    } = &open.place
    else {
        panic!("the terminal daemon wasn't to be asked for {:?}", open.place);
    };
    let Naming::Exactly(name) = &open.name else {
        panic!("the terminal daemon wasn't to be asked for {:?}", open.name);
    };
    TerminalRecord {
        handle: Handle(format!("term_{name}")),
        worktree: None,
        name: name.clone(),
        title: None,
        cwd: cwd.clone(),
        command: Vec::new(),
        env: BTreeMap::new(),
        account: Account::InUse,
        size: Size::cells(80, 24),
        labels: BTreeSet::new(),
        created_ms: 0,
        created_by: Actor::system(),
        incarnation: 1,
        pid: Some(1),
        exit: None,
        status: Status::Unknown,
        status_reason: String::new(),
        last_exit: None,
        progress: None,
        control: Control::default(),
        attached_clients: 0,
        last_output_ms: 0,
        pinned: None,
        chat: None,
        name_from: NameFrom::Given,
    }
}
