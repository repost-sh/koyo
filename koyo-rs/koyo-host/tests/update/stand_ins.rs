//! What the update's tests stand in with: a release that is a folder, and an agent host that
//! answers a watch of its threads.

use std::io::{BufRead as _, BufReader, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::thread::JoinHandle;

use koyo_agent::protocol::ids::{ThreadId, Time};
use koyo_agent::protocol::model::{Beside, Status, ThreadSummary};
use koyo_agent::protocol::wire::PROTOCOL;
use koyo_daemon::DaemonDir;
use koyo_host::blocking::Blocking;
use koyo_host::fetch::{AtMost, Fetch};
use serde_json::{Value, json};

use super::{ADDRESS, RELEASE};

/// A release that is a folder: an address's last part names a file in it. Each address asked
/// for is kept.
pub struct Folder {
    at: PathBuf,
    asked: Mutex<Vec<String>>,
}

impl Folder {
    pub fn at(at: &Path) -> Folder {
        Folder {
            at: at.to_owned(),
            asked: Mutex::new(Vec::new()),
        }
    }

    pub fn asked(&self) -> Vec<String> {
        std::mem::take(&mut *self.asked.lock().unwrap())
    }
}

impl Fetch for Folder {
    fn read(&self, url: &str, _: u64, _: Blocking<'_>) -> Result<Vec<u8>, String> {
        panic!("an update reads nothing whole: {url}")
    }

    fn stream(
        &self,
        url: &str,
        most: u64,
        into: &mut dyn Write,
        _: Blocking<'_>,
    ) -> Result<(), String> {
        self.asked.lock().unwrap().push(url.to_owned());
        let name = url
            .strip_prefix(&format!("{ADDRESS}/"))
            .ok_or("another release")?;
        let held = std::fs::read(self.at.join(name)).map_err(|error| format!("404: {error}"))?;
        let mut into = AtMost { into, left: most };
        into.write_all(&held).map_err(|error| error.to_string())
    }
}

/// A stand-in agent host in `dir` that answers `connections` connections in turn, each its
/// hello, then its watch of the threads with `threads`; then it's gone.
pub fn agent_host(
    dir: &DaemonDir,
    connections: usize,
    threads: Vec<ThreadSummary>,
) -> JoinHandle<()> {
    std::fs::create_dir_all(dir.root()).unwrap();
    let socket = dir.socket();
    let listener = koyo_daemon::bind(&socket).unwrap();
    let threads = serde_json::to_value(threads).unwrap();
    std::thread::spawn(move || {
        for _ in 0..connections {
            let (stream, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut writer = stream;
            let mut answer = |method: &str, result: Value| {
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                let request: Value = serde_json::from_str(&line).unwrap();
                assert_eq!(request["method"], method);
                writeln!(
                    writer,
                    "{}",
                    json!({ "id": request["id"], "result": result })
                )
                .unwrap();
            };
            let hello = json!({
                "protocol": PROTOCOL, "release": RELEASE, "version": 1, "pid": 4242, "busy": true,
            });
            answer("hello", hello);
            answer("threads.watch", threads.clone());
        }
        drop(listener);
        std::fs::remove_file(socket).unwrap();
    })
}

pub fn thread(title: &str, status: Status) -> ThreadSummary {
    ThreadSummary {
        id: ThreadId(title.to_owned()),
        cwd: "/home/ana/app".to_owned(),
        title: title.to_owned(),
        provider: "claude".to_owned(),
        model: None,
        effort: None,
        fast: false,
        permission: None,
        plan: false,
        brief: None,
        status,
        needs: None,
        beside: Beside::default(),
        queued: 0,
        unread: false,
        tab_open: true,
        updated_at: Time("2026-12-06T00:00:00Z".to_owned()),
        said: None,
    }
}
