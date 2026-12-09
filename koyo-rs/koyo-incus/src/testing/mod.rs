//! A stand-in Incus on a unix socket, for this crate's tests and those of the crates that drive
//! Incus through it; built with the `testing` feature. It records every request, answers each
//! as the test's route says, as Incus answers (its JSON envelope, operations waited for), and
//! runs the execs a route starts, each a [`Program`] whose websockets carry what it does
//! (`exec`). A [`Model`] keeps what it's asked to make, as Incus keeps it, and a stand-in serving
//! it ([`Standin::model`]) answers as it holds, its execs ending as their instance stops;
//! [`Standin::here`] answers with this machine's processes and files instead (`here`, `run`).

mod exec;
mod here;
mod model;
mod run;

use std::collections::HashMap;
use std::fmt::Write as _;
use std::fs::{File, OpenOptions, TryLockError};
use std::hash::{DefaultHasher, Hash as _, Hasher as _};
use std::io::{self, BufRead as _, BufReader, Read as _, Write as _};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use parking_lot::{Condvar, Mutex};
use serde_json::{Value, json};

use crate::Client;
use exec::Execs;
pub use exec::{Exec, Program};
pub use model::{Container, Model, Snapshot};

/// How long a test waits for the stand-in to see what it expects before failing.
const PATIENCE: Duration = Duration::from_secs(20);

/// A request the stand-in received.
#[derive(Clone, Debug)]
pub struct Request {
    pub method: String,
    /// The path and query, as sent.
    pub target: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Request {
    pub fn path(&self) -> &str {
        self.target.split('?').next().unwrap_or_default()
    }

    /// The value of the query's `key`, decoded.
    pub fn query(&self, key: &str) -> Option<String> {
        let (_, query) = self.target.split_once('?')?;
        query
            .split('&')
            .filter_map(|pair| pair.split_once('='))
            .find(|(name, _)| *name == key)
            .map(|(_, value)| {
                percent_encoding::percent_decode_str(value)
                    .decode_utf8_lossy()
                    .into_owned()
            })
    }

    /// The project the request names, the default one when it names none.
    pub fn project(&self) -> String {
        self.query("project").unwrap_or_else(|| "default".to_owned())
    }

    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }

    /// The body, as JSON; null for one that isn't.
    pub fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap_or(Value::Null)
    }
}

/// How the stand-in answers a request.
pub enum Reply {
    Sync(Value),
    /// A sync answer in chunks, as Go sends a body it doesn't know the length of.
    Chunked(Value),
    /// A sync answer with the object's `ETag`.
    Tagged(Value, String),
    /// An operation started, which ends as this rendering of it says.
    Operation(Value),
    Error(u16, String),
    /// A file's contents, of an `X-Incus-type`.
    File(&'static [u8], &'static str),
    /// A file's contents, read here.
    Read(Vec<u8>),
    /// An exec started, running `Program` once its websockets are joined.
    Exec(Program),
}

type Route = Box<dyn Fn(&Request) -> Reply + Send + Sync>;

struct Shared {
    route: Route,
    requests: Mutex<Vec<Request>>,
    /// Operations by id, each with its rendering once it has ended.
    operations: Mutex<HashMap<String, Option<Value>>>,
    ended: Condvar,
    /// What the stand-in saw, in order: "pong control", "control {…}", "killed"…
    events: Mutex<Vec<String>>,
    happened: Condvar,
    execs: Execs,
}

/// A stand-in Incus, listening until the test's process ends.
pub struct Standin {
    pub socket: PathBuf,
    shared: Arc<Shared>,
}

impl Standin {
    /// A stand-in in a folder of its own for `name` under the build's target folder
    /// (`Scratch`), answering as `route` says.
    pub fn start(
        name: &str,
        route: impl Fn(&Request) -> Reply + Send + Sync + 'static,
    ) -> io::Result<Standin> {
        let scratch = Scratch::take(name)?;
        Standin::listen(&scratch.socket(), Some(scratch.held), Box::new(route))
    }

    /// A stand-in whose every instance runs its execs for real on this machine, exactly as they
    /// are asked for, and acts on this machine's files at the paths given (`here`); in the
    /// folder of its own `start` makes for `name`, where a test keeps what its execs use.
    pub fn here(name: &str) -> io::Result<Standin> {
        Standin::start(name, here::answer)
    }

    /// A stand-in answering as `model` holds, in the folder of its own `start` makes for `name`.
    pub fn model(name: &str, model: &Arc<Model>) -> io::Result<Standin> {
        let scratch = Scratch::take(name)?;
        Standin::modelled(&scratch.socket(), Some(scratch.held), model)
    }

    /// A stand-in listening at `socket`, answering as `model` holds: an instance's execs it
    /// runs end as the model stops the instance.
    pub fn model_at(socket: &Path, model: &Arc<Model>) -> io::Result<Standin> {
        Standin::modelled(socket, None, model)
    }

    /// A stand-in listening at `socket`, answering as `route` says.
    pub fn at(
        socket: &Path,
        route: impl Fn(&Request) -> Reply + Send + Sync + 'static,
    ) -> io::Result<Standin> {
        Standin::listen(socket, None, Box::new(route))
    }

    fn modelled(socket: &Path, held: Option<File>, model: &Arc<Model>) -> io::Result<Standin> {
        let answering = Arc::clone(model);
        let route = move |request: &Request| answering.answer(request);
        let standin = Standin::listen(socket, held, Box::new(route))?;
        model.serve(&standin.shared);
        Ok(standin)
    }

    /// A stand-in listening at `socket`, answering as `route` says, which keeps `held`, the lock
    /// on the folder it took for itself, while it listens.
    fn listen(socket: &Path, held: Option<File>, route: Route) -> io::Result<Standin> {
        let listener = UnixListener::bind(socket)?;
        let shared = Arc::new(Shared {
            route,
            requests: Mutex::new(Vec::new()),
            operations: Mutex::new(HashMap::new()),
            ended: Condvar::new(),
            events: Mutex::new(Vec::new()),
            happened: Condvar::new(),
            execs: Execs::default(),
        });
        let serving = shared.clone();
        thread::Builder::new()
            .name("incus-standin".to_owned())
            .spawn(move || {
                let _held = held;
                for stream in listener.incoming().flatten() {
                    let shared = serving.clone();
                    let _ = thread::Builder::new()
                        .name("incus-standin-request".to_owned())
                        .spawn(move || serve(&shared, stream));
                }
            })?;
        Ok(Standin {
            socket: socket.to_owned(),
            shared,
        })
    }

    /// A client of the stand-in, for the project `koyo`.
    pub fn client(&self) -> Client {
        Client::new(&self.socket, "koyo")
    }

    pub fn requests(&self) -> Vec<Request> {
        self.shared.requests.lock().clone()
    }

    /// The requests but the operations' waits.
    pub fn changes(&self) -> Vec<Request> {
        let mut requests = self.requests();
        requests.retain(|request| !request.path().ends_with("/wait"));
        requests
    }

    pub fn events(&self) -> Vec<String> {
        self.shared.events.lock().clone()
    }

    /// The execs it was asked for, in order, as their requests said.
    pub fn execs(&self) -> Vec<Exec> {
        self.requests().iter().filter_map(Exec::of).collect()
    }

    /// Checks that none of `values` is on the command line of any exec: in its argv, or in its
    /// request's environment, which Incus puts on the command line of the process it runs the
    /// exec with (`incusd forkexec … -- env NAME=value … -- cmd …`).
    ///
    /// # Panics
    ///
    /// When one is: the test fails there.
    pub fn assert_nothing_on_a_command_line(&self, values: &[&str]) {
        for exec in self.execs() {
            let given = exec.environment.iter().map(|(name, value)| format!("{name}={value}"));
            let line: Vec<String> = given.chain(exec.argv.iter().cloned()).collect();
            for value in values {
                let carried = line.iter().any(|word| word.contains(value));
                assert!(!carried, "{value:?} is on the command line {line:?}");
            }
        }
    }

    /// Waits until the stand-in has seen `event`.
    ///
    /// # Panics
    ///
    /// When it hasn't within a while: the test fails there.
    pub fn wait_for(&self, event: &str) {
        let deadline = Instant::now() + PATIENCE;
        let mut events = self.shared.events.lock();
        while !events.iter().any(|seen| seen == event) {
            let late = self.shared.happened.wait_until(&mut events, deadline).timed_out();
            assert!(!late, "the stand-in never saw {event:?}; it saw {:?}", *events);
        }
    }
}

/// A folder of its own for a stand-in for `name`, under the build's target folder, emptied: the
/// first of the name's folders no stand-in holds, each named by a few digits of a hash of `name`
/// and its number, as a socket's path holds about a hundred bytes. The lock beside it holds it,
/// which its stand-in keeps while it listens, until its process ends: two processes that run one
/// test at once, or two stand-ins started for one name, never share a folder, nor does a client
/// of one reach the other. A test that needs sockets of its own and no stand-in takes one too,
/// and keeps it while it runs.
pub struct Scratch {
    folder: PathBuf,
    held: File,
}

impl Scratch {
    pub fn take(name: &str) -> io::Result<Scratch> {
        let mut hasher = DefaultHasher::new();
        name.hash(&mut hasher);
        let stem = format!("{:06x}", hasher.finish() & 0xff_ffff);
        let root = Path::new(env!("KOYO_TARGET_DIR")).join("ti");
        std::fs::create_dir_all(&root)?;
        let mut number = 0_u32;
        loop {
            let held = OpenOptions::new()
                .write(true)
                .create(true)
                .truncate(false)
                .open(root.join(format!("{stem}.{number}.lock")))?;
            match held.try_lock() {
                Ok(()) => {
                    let folder = root.join(format!("{stem}.{number}"));
                    let _ = std::fs::remove_dir_all(&folder);
                    std::fs::create_dir_all(&folder)?;
                    return Ok(Scratch { folder, held });
                }
                Err(TryLockError::WouldBlock) => number += 1,
                Err(TryLockError::Error(error)) => return Err(error),
            }
        }
    }

    /// The folder, empty when it was taken.
    pub fn folder(&self) -> &Path {
        &self.folder
    }

    fn socket(&self) -> PathBuf {
        self.folder.join("incus.sock")
    }
}

impl Shared {
    fn event(&self, event: impl Into<String>) {
        self.events.lock().push(event.into());
        self.happened.notify_all();
    }

    /// A new operation, running; its rendering as `wait` answers it.
    fn operation(&self, metadata: &Value) -> Value {
        let mut operations = self.operations.lock();
        let id = format!("op-{}", operations.len() + 1);
        operations.insert(id.clone(), None);
        json!({ "id": id, "status": "Running", "status_code": 103, "metadata": metadata })
    }

    /// Ends the operation `id` as `ended` renders it.
    fn end(&self, id: &str, ended: Value) {
        self.operations.lock().insert(id.to_owned(), Some(ended));
        self.ended.notify_all();
    }

    fn wait(&self, id: &str) -> Option<Value> {
        let mut operations = self.operations.lock();
        loop {
            match operations.get(id) {
                None => return None,
                Some(Some(ended)) => return Some(ended.clone()),
                Some(None) => self.ended.wait(&mut operations),
            }
        }
    }
}

fn serve(shared: &Arc<Shared>, stream: UnixStream) {
    let Ok(reading) = stream.try_clone() else {
        return;
    };
    let mut reader = BufReader::new(reading);
    let Some(request) = read_request(&mut reader) else {
        return;
    };
    assert!(reader.buffer().is_empty(), "a request with more than its body");
    shared.requests.lock().push(request.clone());
    let path = request.path().to_owned();
    if let Some(rest) = path.strip_prefix("/1.0/operations/") {
        if let Some(id) = rest.strip_suffix("/wait") {
            let reply = match shared.wait(id) {
                Some(ended) => Reply::Sync(ended),
                None => Reply::Error(404, "Operation not found".to_owned()),
            };
            return write_answer(&stream, answer(shared, reply));
        }
        if let Some(id) = rest.strip_suffix("/websocket") {
            return shared.execs.join(shared, id, &request, stream);
        }
    }
    let reply = (shared.route)(&request);
    if let Reply::Exec(program) = reply {
        let started = shared.execs.start(shared, &request, program);
        return write_answer(&stream, (202, Vec::new(), async_body(&started), false));
    }
    write_answer(&stream, answer(shared, reply));
}

type Answer = (u16, Vec<(&'static str, String)>, Vec<u8>, bool);

fn async_body(operation: &Value) -> Vec<u8> {
    let id = operation["id"].as_str().unwrap_or_default();
    let body = json!({
        "type": "async", "status": "Operation created", "status_code": 100,
        "operation": format!("/1.0/operations/{id}"), "error_code": 0, "error": "",
        "metadata": operation,
    });
    body.to_string().into_bytes()
}

/// A reply as Incus writes it: its status, headers, body, and whether it goes in chunks.
fn answer(shared: &Shared, reply: Reply) -> Answer {
    let sync = |metadata: &Value| {
        let body = json!({
            "type": "sync", "status": "Success", "status_code": 200, "operation": "",
            "error_code": 0, "error": "", "metadata": metadata,
        });
        body.to_string().into_bytes()
    };
    match reply {
        Reply::Sync(metadata) => (200, Vec::new(), sync(&metadata), false),
        Reply::Chunked(metadata) => (200, Vec::new(), sync(&metadata), true),
        Reply::Tagged(metadata, etag) => {
            let headers = vec![("ETag", format!("\"{etag}\""))];
            (200, headers, sync(&metadata), false)
        }
        Reply::Operation(mut ended) => {
            let started = shared.operation(&Value::Null);
            let id = started["id"].as_str().unwrap_or_default().to_owned();
            ended["id"] = json!(id);
            shared.end(&id, ended);
            (202, Vec::new(), async_body(&started), false)
        }
        Reply::Error(code, message) => {
            let body = json!({
                "type": "error", "status": "", "status_code": 0, "operation": "",
                "error_code": code, "error": message, "metadata": null,
            });
            (code, Vec::new(), body.to_string().into_bytes(), false)
        }
        Reply::File(contents, kind) => (200, file_headers(kind), contents.to_vec(), false),
        Reply::Read(contents) => (200, file_headers("file"), contents, false),
        Reply::Exec(_) => {
            let body = json!({
                "type": "error", "status": "", "status_code": 0, "operation": "",
                "error_code": 400, "error": "An exec answers only an exec", "metadata": null,
            });
            (400, Vec::new(), body.to_string().into_bytes(), false)
        }
    }
}

fn file_headers(kind: &str) -> Vec<(&'static str, String)> {
    vec![
        ("X-Incus-type", kind.to_owned()),
        ("X-Incus-uid", "1000".to_owned()),
        ("Content-Type", "application/octet-stream".to_owned()),
    ]
}

fn write_answer(mut stream: &UnixStream, (status, headers, body, chunked): Answer) {
    let mut head = format!("HTTP/1.1 {status} Whatever\r\nContent-Type: application/json\r\n");
    for (name, value) in headers {
        let _ = write!(head, "{name}: {value}\r\n");
    }
    let written = if chunked {
        head.push_str("Transfer-Encoding: chunked\r\n\r\n");
        let mut bytes = head.into_bytes();
        for chunk in body.chunks(7) {
            bytes.extend_from_slice(format!("{:x}\r\n", chunk.len()).as_bytes());
            bytes.extend_from_slice(chunk);
            bytes.extend_from_slice(b"\r\n");
        }
        bytes.extend_from_slice(b"0\r\n\r\n");
        stream.write_all(&bytes)
    } else {
        let _ = write!(head, "Content-Length: {}\r\n\r\n", body.len());
        stream
            .write_all(head.as_bytes())
            .and_then(|()| stream.write_all(&body))
    };
    drop(written);
}

fn read_request(reader: &mut BufReader<UnixStream>) -> Option<Request> {
    let mut head = Vec::new();
    while !head.ends_with(b"\r\n\r\n") {
        if reader.read_until(b'\n', &mut head).ok()? == 0 {
            return None;
        }
    }
    let mut fields = [httparse::EMPTY_HEADER; 32];
    let mut parsed = httparse::Request::new(&mut fields);
    parsed.parse(&head).ok()?;
    let headers: Vec<(String, String)> = parsed
        .headers
        .iter()
        .map(|field| {
            let value = String::from_utf8_lossy(field.value).into_owned();
            (field.name.to_owned(), value)
        })
        .collect();
    let mut request = Request {
        method: parsed.method?.to_owned(),
        target: parsed.path?.to_owned(),
        headers,
        body: Vec::new(),
    };
    if request.header("Transfer-Encoding") == Some("chunked") {
        request.body = read_chunks(reader)?;
    } else if let Some(length) = request.header("Content-Length") {
        request.body = vec![0; length.parse().ok()?];
        reader.read_exact(&mut request.body).ok()?;
    }
    Some(request)
}

fn read_chunks(reader: &mut BufReader<UnixStream>) -> Option<Vec<u8>> {
    let mut body = Vec::new();
    loop {
        let mut line = String::new();
        reader.read_line(&mut line).ok()?;
        let size = usize::from_str_radix(line.trim(), 16).ok()?;
        let mut chunk = vec![0; size + 2];
        reader.read_exact(&mut chunk).ok()?;
        if size == 0 {
            return Some(body);
        }
        body.extend_from_slice(&chunk[..size]);
    }
}
