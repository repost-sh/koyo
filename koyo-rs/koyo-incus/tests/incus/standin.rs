//! A stand-in Incus on a unix socket in a test's folder: it records every request, answers each
//! as the test's route says, as Incus answers (its JSON envelope, operations waited for), and
//! runs execs whose websockets echo (`standin_exec`).

use std::collections::HashMap;
use std::fmt::Write as _;
use std::hash::{DefaultHasher, Hash as _, Hasher as _};
use std::io::{BufRead as _, BufReader, Read as _, Write as _};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use koyo_incus::Client;
use parking_lot::{Condvar, Mutex};
use serde_json::{Value, json};

use super::standin_exec::Execs;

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

    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }

    pub fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap()
    }
}

/// How the stand-in answers a request.
pub enum Reply {
    Sync(Value),
    /// A sync answer in chunks, as Go sends a body it doesn't know the length of.
    Chunked(Value),
    /// A sync answer with the object's `ETag`.
    Tagged(Value, &'static str),
    /// An operation started, which ends as this rendering of it says.
    Operation(Value),
    Error(u16, &'static str),
    /// A file's contents, of an `X-Incus-type`.
    File(&'static [u8], &'static str),
}

type Route = Box<dyn Fn(&Request) -> Reply + Send + Sync>;

pub struct Shared {
    route: Route,
    requests: Mutex<Vec<Request>>,
    /// Operations by id, each with its rendering once it has ended.
    operations: Mutex<HashMap<String, Option<Value>>>,
    ended: Condvar,
    /// What the stand-in saw, in order: "pong control", "control {…}", "killed"…
    events: Mutex<Vec<String>>,
    happened: Condvar,
    pub execs: Execs,
}

pub struct Standin {
    pub socket: PathBuf,
    shared: Arc<Shared>,
}

impl Standin {
    /// A stand-in in a folder of its own, answering as `route` says.
    pub fn start(name: &str, route: impl Fn(&Request) -> Reply + Send + Sync + 'static) -> Standin {
        let mut hasher = DefaultHasher::new();
        name.hash(&mut hasher);
        let folder = Path::new(env!("KOYO_TARGET_DIR"))
            .join("ti")
            .join(format!("{:06x}", hasher.finish() & 0xff_ffff));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        let socket = folder.join("incus.sock");
        let listener = UnixListener::bind(&socket).unwrap();
        let shared = Arc::new(Shared {
            route: Box::new(route),
            requests: Mutex::new(Vec::new()),
            operations: Mutex::new(HashMap::new()),
            ended: Condvar::new(),
            events: Mutex::new(Vec::new()),
            happened: Condvar::new(),
            execs: Execs::default(),
        });
        let serving = shared.clone();
        thread::spawn(move || {
            for stream in listener.incoming() {
                let shared = serving.clone();
                thread::spawn(move || serve(&shared, stream.unwrap()));
            }
        });
        Standin { socket, shared }
    }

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

    /// Waits until the stand-in has seen `event`.
    pub fn wait_for(&self, event: &str) {
        let deadline = Instant::now() + PATIENCE;
        let mut events = self.shared.events.lock();
        while !events.iter().any(|seen| seen == event) {
            let late = self.shared.happened.wait_until(&mut events, deadline).timed_out();
            assert!(!late, "the stand-in never saw {event:?}; it saw {:?}", *events);
        }
    }
}

impl Shared {
    pub fn event(&self, event: impl Into<String>) {
        self.events.lock().push(event.into());
        self.happened.notify_all();
    }

    /// A new operation, running; its rendering as `wait` answers it.
    pub fn operation(&self, metadata: &Value) -> Value {
        let mut operations = self.operations.lock();
        let id = format!("op-{}", operations.len() + 1);
        operations.insert(id.clone(), None);
        json!({ "id": id, "status": "Running", "status_code": 103, "metadata": metadata })
    }

    /// Ends the operation `id` as `ended` renders it.
    pub fn end(&self, id: &str, ended: Value) {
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
    let mut reader = BufReader::new(stream.try_clone().unwrap());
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
                None => Reply::Error(404, "Operation not found"),
            };
            return write_answer(&stream, answer(shared, reply));
        }
        if let Some(id) = rest.strip_suffix("/websocket") {
            return shared.execs.join(shared, id, &request, stream);
        }
    }
    if request.method == "POST" && path.ends_with("/exec") {
        let started = shared.execs.start(shared, &request);
        return write_answer(&stream, (202, Vec::new(), async_body(&started), false));
    }
    let reply = (shared.route)(&request);
    write_answer(&stream, answer(shared, reply));
}

type Answer = (u16, Vec<(&'static str, String)>, Vec<u8>, bool);

fn async_body(operation: &Value) -> Vec<u8> {
    let id = operation["id"].as_str().unwrap();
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
        Reply::Tagged(metadata, etag) => (200, vec![("ETag", format!("\"{etag}\""))], sync(&metadata), false),
        Reply::Operation(mut ended) => {
            let started = shared.operation(&Value::Null);
            let id = started["id"].as_str().unwrap().to_owned();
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
        Reply::File(contents, kind) => {
            let headers = vec![
                ("X-Incus-type", kind.to_owned()),
                ("X-Incus-uid", "1000".to_owned()),
                ("Content-Type", "application/octet-stream".to_owned()),
            ];
            (200, headers, contents.to_vec(), false)
        }
    }
}

fn write_answer(mut stream: &UnixStream, (status, headers, body, chunked): Answer) {
    let mut head = format!("HTTP/1.1 {status} Whatever\r\nContent-Type: application/json\r\n");
    for (name, value) in headers {
        write!(head, "{name}: {value}\r\n").unwrap();
    }
    if chunked {
        head.push_str("Transfer-Encoding: chunked\r\n\r\n");
        stream.write_all(head.as_bytes()).unwrap();
        for chunk in body.chunks(7) {
            stream.write_all(format!("{:x}\r\n", chunk.len()).as_bytes()).unwrap();
            stream.write_all(chunk).unwrap();
            stream.write_all(b"\r\n").unwrap();
        }
        stream.write_all(b"0\r\n\r\n").unwrap();
    } else {
        write!(head, "Content-Length: {}\r\n\r\n", body.len()).unwrap();
        stream.write_all(head.as_bytes()).unwrap();
        stream.write_all(&body).unwrap();
    }
}

fn read_request(reader: &mut BufReader<UnixStream>) -> Option<Request> {
    let mut head = Vec::new();
    while !head.ends_with(b"\r\n\r\n") {
        if reader.read_until(b'\n', &mut head).unwrap() == 0 {
            return None;
        }
    }
    let mut fields = [httparse::EMPTY_HEADER; 32];
    let mut parsed = httparse::Request::new(&mut fields);
    parsed.parse(&head).unwrap();
    let headers: Vec<(String, String)> = parsed
        .headers
        .iter()
        .map(|field| (field.name.to_owned(), String::from_utf8(field.value.to_vec()).unwrap()))
        .collect();
    let mut request = Request {
        method: parsed.method.unwrap().to_owned(),
        target: parsed.path.unwrap().to_owned(),
        headers,
        body: Vec::new(),
    };
    if request.header("Transfer-Encoding") == Some("chunked") {
        request.body = read_chunks(reader);
    } else if let Some(length) = request.header("Content-Length") {
        request.body = vec![0; length.parse().unwrap()];
        reader.read_exact(&mut request.body).unwrap();
    }
    Some(request)
}

fn read_chunks(reader: &mut BufReader<UnixStream>) -> Vec<u8> {
    let mut body = Vec::new();
    loop {
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        let size = usize::from_str_radix(line.trim(), 16).unwrap();
        let mut chunk = vec![0; size + 2];
        reader.read_exact(&mut chunk).unwrap();
        if size == 0 {
            return body;
        }
        body.extend_from_slice(&chunk[..size]);
    }
}
