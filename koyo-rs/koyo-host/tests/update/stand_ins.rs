//! What the update's tests stand in with: a release that is a folder, and an agent host that
//! answers a follow of its threads.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use koyo_agent::ids::{ThreadId, Time};
use koyo_agent::model::{Beside, Status, ThreadSummary};
use koyo_chat_api::stand_in::{Reply, StandIn};
use koyo_daemon::DaemonDir;
use koyo_host::blocking::Blocking;
use koyo_host::fetch::{AtMost, Fetch};

use super::ADDRESS;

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

/// A stand-in agent host in `dir` whose chats are `threads`, until it's stopped.
pub fn agent_host(dir: &DaemonDir, threads: Vec<ThreadSummary>) -> StandIn {
    std::fs::create_dir_all(dir.root()).unwrap();
    let listener = koyo_daemon::bind(&dir.socket()).unwrap();
    let threads = serde_json::to_value(threads).unwrap();
    StandIn::serve(listener, move |call| match call.method {
        "FollowThreads" => Reply::of(threads.clone()),
        method => panic!("the agent host wasn't to be asked {method}"),
    })
    .unwrap()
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
        context_window: None,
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
