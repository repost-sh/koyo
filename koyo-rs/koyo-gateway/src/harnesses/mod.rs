//! The harnesses' files, the same on every device of the pool (`docs/hosts.md` 5.2): each
//! listed file (`list`) is a record of kind `file`, named `<harness>/<path under its folder>`,
//! whose value is its contents, by their hash, with whether it runs as a program, or that it's
//! removed; the `mcpServers` of Claude Code's global config is one record, its JSON. The
//! gateway's process finds the harnesses' folders where the person's login shell says, watches
//! the list on its own machine (`watch`), records what changed there, follows the pool's
//! records, and writes here what other devices changed (`write`), each step as `reconcile`
//! decides from what the file holds here, what this device last synced of it, and the pool's
//! record.
//!
//! On start, and after each burst of changes here, the whole list is read again (`scan`) and
//! every name decided; the records the gateway takes are decided as they come, those that came
//! together at once. What changed here is recorded together, saved and passed on as one. One
//! thread does it all, so a change here and one from the pool are decided one after the other.
//! A file this thread writes is seen changed and decided again, and is found in step: nothing
//! is recorded back. A record is stamped with the file's modification time, so the later change
//! wins wherever two devices meet, a device back from away or newly joined among them.
//!
//! The harnesses themselves, each device's version of each and installing the pool's, are
//! `versions`'.
//!
//! It runs only in a gateway told `--harnesses`, which the machine's own gateway job is, in the
//! login environment of its user's shell, read once (`koyo_daemon::login`): the home it names
//! (`list::Home`), and the `PATH` the harnesses and their installers are found on.

mod install;
mod list;
mod reconcile;
mod scan;
mod sought;
mod versions;
mod watch;
mod write;

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::fs::File;
use std::io::{self, Read as _};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, RecvTimeoutError, Sender, select};
use koyo_gateway_control::framing::{self, FrameError};
use koyo_gateway_control::{Failure, Followed, Key, Kind, Page, Record, Sha256, Value};

use self::list::{Home, Place};
use self::reconcile::{Step, Synced, decide, says};
use self::scan::{Holds, Local, Scanner, Seen, copy_hashing, mcp_servers};
use self::watch::Watch;
use crate::gateway::{Gateway, Over, Writing};

/// The kind of the harnesses' files' records.
const KIND: &str = "file";
/// What this device last synced, in the gateway's folder.
const SYNCED_FILE: &str = "harness-files.json";
/// How long the list must be quiet before it's read again, so an editor's or a harness's
/// burst of writes is read once.
const SETTLE: Duration = Duration::from_millis(50);
/// The longest a burst is let settle before the list is read anyway.
const MOST_SETTLE: Duration = Duration::from_millis(500);

/// What the gateway says of the records followed.
enum Heard {
    /// Those held as following began.
    Began(Vec<Record>),
    Taken(Vec<Record>),
    Dropped(Vec<Key>),
}

/// A listed name to decide: where it is here, and what it is.
type Seeing = (String, Place, Seen);

/// Keeps the harnesses of the user this process runs as, and their files, in step with the
/// pool's records, on threads of their own, for as long as the daemon runs: the first reads the
/// user's login environment, which may take a while, then keeps the files, and starts the
/// thread that keeps the harnesses' versions.
pub fn start(gateway: &Arc<Gateway>) -> io::Result<()> {
    let gateway = Arc::clone(gateway);
    spawn("gateway-harnesses", move || {
        let login = match login() {
            Ok(login) => login,
            Err(error) => return log::error!("couldn't read the login environment: {error}"),
        };
        if let Err(error) = versions::start(Arc::clone(&gateway), login.clone()) {
            log::error!("couldn't keep the harnesses' versions: {error}");
        }
        match Files::start(gateway, &login) {
            Ok((files, hearing, nudged)) => files.run(&hearing, &nudged),
            Err(error) => log::error!("couldn't keep the harnesses' files: {error}"),
        }
    })
}

/// The login environment of the user this process runs as.
fn login() -> Result<Vec<(OsString, OsString)>, String> {
    let shell = koyo_daemon::user_shell(std::env::var_os("SHELL"))
        .ok_or("no shell: SHELL is unset and the user database has none")?;
    koyo_daemon::login::environment(&shell)
}

fn spawn(name: &str, body: impl FnOnce() + Send + 'static) -> io::Result<()> {
    std::thread::Builder::new()
        .name(name.to_owned())
        .spawn(body)
        .map(drop)
}

/// The records of `kind` the gateway holds, and each change to them, which a thread called
/// `name` hears.
fn followed(gateway: &Gateway, kind: &Kind, name: &str) -> Result<Receiver<Heard>, String> {
    let (ours, theirs) = UnixStream::pair().map_err(|error| error.to_string())?;
    (gateway.follow_records(kind.clone(), theirs))
        .map_err(|error| format!("couldn't follow the records: {error}"))?;
    let (heard, hearing) = crossbeam_channel::unbounded();
    let following = kind.clone();
    spawn(name, move || {
        if let Err(error) = follow(&ours, &heard) {
            log::warn!("stopped following the records of kind {following}: {error}");
        }
    })
    .map_err(|error| error.to_string())?;
    Ok(hearing)
}

/// Reads what the gateway sends a follower of a kind's records onto `heard`.
fn follow(stream: &UnixStream, heard: &Sender<Heard>) -> Result<(), FrameError> {
    framing::read::<Result<(), Failure>>(stream)?
        .map_err(|failure| FrameError::from(io::Error::other(failure.to_string())))?;
    let mut began = Vec::new();
    loop {
        let page: Page = framing::read(stream)?;
        began.extend(page.records);
        if page.last {
            break;
        }
    }
    let _ = heard.send(Heard::Began(began));
    loop {
        let heard_now = match framing::read(stream)? {
            Followed::Taken(records) => Heard::Taken(records),
            Followed::Dropped(keys) => Heard::Dropped(keys),
        };
        if heard.send(heard_now).is_err() {
            return Ok(());
        }
    }
}

/// The thread that keeps the files in step.
struct Files {
    gateway: Arc<Gateway>,
    home: Home,
    kind: Kind,
    /// The pool's records of the files, by name, as the gateway holds them.
    held: BTreeMap<String, Record>,
    synced: Synced,
    scanner: Scanner,
    watch: Watch,
}

impl Files {
    /// The files of the home the login environment `login` names, what was synced of them, a
    /// watch of them that nudges, and the records followed, which a thread of its own hears.
    fn start(
        gateway: Arc<Gateway>,
        login: &[(OsString, OsString)],
    ) -> Result<(Files, Receiver<Heard>, Receiver<()>), String> {
        let root = gateway.config.dir.root().to_owned();
        let home = Home::of(root.parent().unwrap_or(&root), login)?;
        let kind: Kind = KIND.parse()?;
        let synced = Synced::load(root.join(SYNCED_FILE))
            .map_err(|error| format!("couldn't read what was synced: {error}"))?;
        let (watching, nudged) = crossbeam_channel::unbounded();
        let watch = Watch::new(watching).map_err(|error| format!("couldn't watch: {error}"))?;
        let hearing = followed(&gateway, &kind, "gateway-harness-records")?;
        let files = Files {
            gateway,
            home,
            kind,
            held: BTreeMap::new(),
            synced,
            scanner: Scanner::default(),
            watch,
        };
        Ok((files, hearing, nudged))
    }

    fn run(mut self, hearing: &Receiver<Heard>, nudged: &Receiver<()>) {
        let Ok(Heard::Began(records)) = hearing.recv() else {
            return log::warn!("the harnesses' files' records weren't sent");
        };
        self.hold(records);
        self.everything();
        loop {
            select! {
                recv(hearing) -> heard => {
                    let Ok(heard) = heard else {
                        break;
                    };
                    if !self.hear(heard, hearing) {
                        break;
                    }
                }
                recv(nudged) -> nudge => {
                    if nudge.is_err() {
                        break;
                    }
                    settle(nudged);
                    self.everything();
                }
            }
        }
        log::warn!("stopped keeping the harnesses' files");
    }

    fn hold(&mut self, records: Vec<Record>) {
        for record in records {
            self.held.insert(record.key().name.as_str().to_owned(), record);
        }
    }

    /// Takes in `heard`, and all else the gateway said meanwhile, then decides together each
    /// name taken: false once the gateway's following ended.
    fn hear(&mut self, heard: Heard, hearing: &Receiver<Heard>) -> bool {
        let mut names = BTreeSet::new();
        let mut next = Some(heard);
        while let Some(heard) = next {
            match heard {
                Heard::Taken(records) => {
                    let taken = records.iter().map(|record| record.key().name.as_str());
                    names.extend(taken.map(str::to_owned));
                    self.hold(records);
                }
                Heard::Dropped(keys) => {
                    for key in keys {
                        self.held.remove(key.name.as_str());
                    }
                }
                Heard::Began(_) => return false,
            }
            next = hearing.try_recv().ok();
        }
        let seeing = (names.into_iter())
            .filter_map(|name| {
                let place = self.home.list.place(&name)?;
                let seen = self.scanner.seen(&self.home, &place);
                Some((name, place, seen))
            })
            .collect();
        self.decide_all(seeing);
        true
    }

    /// Reads the whole list again and decides every name here, in the pool or last synced.
    fn everything(&mut self) {
        let found = self.scanner.scan(&self.home);
        let names: BTreeSet<String> = (found.files.keys())
            .chain(self.held.keys())
            .chain(self.synced.names())
            .cloned()
            .collect();
        let seeing = (names.into_iter())
            .filter_map(|name| {
                let place = self.home.list.place(&name)?;
                let seen = found.seen(&name);
                Some((name, place, seen))
            })
            .collect();
        self.decide_all(seeing);
        self.watch.arm(&self.home, &found.led_to);
    }

    /// Does with each name, at its place, seen here as it is, what `reconcile` says: writes here
    /// what the pool says, and records together what changed here.
    fn decide_all(&mut self, seeing: Vec<Seeing>) {
        let mut changed = Vec::new();
        for (name, place, seen) in seeing {
            let local = match seen {
                Seen::Here(local) => Some(local),
                Seen::Absent => None,
                Seen::Unknown => continue,
            };
            let file = place.file(&self.home);
            let record = self.held.get(&name);
            match decide(local.as_ref(), self.synced.get(&name, &file), record) {
                Step::Nothing => {}
                Step::Agreed(holds) => self.synced.set(&name, &file, holds),
                Step::Record => changed.push((name, place, file, local)),
                Step::Take => {
                    let taken = record.map(|record| self.take(&place, record));
                    match taken {
                        Some(Ok(holds)) => self.synced.set(&name, &file, holds),
                        Some(Err(error)) => log::warn!("{name}: {error}"),
                        None => {}
                    }
                }
            }
        }
        self.record(changed);
        self.synced.save();
    }

    /// Records, together, what each name `changed` holds here, or that it's gone.
    fn record(&mut self, changed: Vec<(String, Place, PathBuf, Option<Local>)>) {
        if changed.is_empty() {
            return;
        }
        let mut writings = Vec::with_capacity(changed.len());
        let mut noted = Vec::with_capacity(changed.len());
        for (name, place, file, local) in changed {
            match self.writing(&name, &place, local.as_ref()) {
                Ok((writing, holds)) => {
                    writings.push(writing);
                    noted.push((name, file, holds));
                }
                Err(error) => log::warn!("{name}: {error}"),
            }
        }
        let held_now = match self.gateway.write_records(writings) {
            Ok(held_now) => held_now,
            Err(failure) => return log::warn!("couldn't record the harnesses' files: {failure}"),
        };
        log::info!("recorded {} of the harnesses' files", noted.len());
        for ((name, file, holds), record) in noted.into_iter().zip(held_now) {
            if says(&record).is_ok_and(|said| said == holds) {
                self.synced.set(&name, &file, holds);
            } else {
                log::info!("{name} changed in the pool meanwhile, which is decided as it comes");
            }
        }
    }

    /// The record of `name`, at `place`, saying what it holds here, `local`, or that it's gone,
    /// written over the pool's record of it this thread decided from; and what it says it
    /// holds.
    fn writing(
        &self,
        name: &str,
        place: &Place,
        local: Option<&Local>,
    ) -> Result<(Writing, Option<Holds>), String> {
        let key = Key {
            kind: self.kind.clone(),
            name: name.parse()?,
        };
        let over = Over::Seen(self.held.get(name).cloned());
        let Some(local) = local else {
            let removed = Writing {
                key,
                value: Value::Removed,
                contents: None,
                changed: None,
                over,
            };
            return Ok((removed, None));
        };
        let kept = |error: io::Error| format!("couldn't keep its contents: {error}");
        let mut temp = self.gateway.contents.temp().map_err(kept)?;
        let (sha256, size) = match place {
            Place::File { path, .. } => {
                let file = File::open(path)
                    .map_err(|error| format!("couldn't read {}: {error}", path.display()))?;
                copy_hashing(file, &mut temp.file).map_err(kept)?
            }
            Place::McpServers => {
                let bytes = mcp_servers(&self.home)?
                    .map(|(_, bytes)| bytes)
                    .ok_or("Claude Code's mcpServers went meanwhile")?;
                copy_hashing(bytes.as_slice(), &mut temp.file).map_err(kept)?
            }
        };
        let executable = local.holds.executable;
        let writing = Writing {
            key,
            value: Value::Contents {
                sha256,
                size,
                executable,
            },
            contents: Some(temp.whole().map_err(kept)?),
            changed: Some(local.modified),
            over,
        };
        Ok((writing, Some(Holds { sha256, executable })))
    }

    /// Writes at `place` what `record` says: what it holds now.
    fn take(&self, place: &Place, record: &Record) -> Result<Option<Holds>, String> {
        let said = says(record)?;
        let env = &self.home.env;
        match (place, said) {
            (Place::File { path, .. }, Some(holds)) => {
                write::put(env, path, &self.contents(holds.sha256)?, holds.executable)?;
            }
            (Place::File { path, top }, None) => write::remove(path, top.as_deref())
                .map_err(|error| format!("couldn't remove {}: {error}", path.display()))?,
            (Place::McpServers, Some(holds)) => {
                write::mcp_servers(env, Some(&self.contents(holds.sha256)?))?;
            }
            (Place::McpServers, None) => write::mcp_servers(env, None)?,
        }
        log::debug!("wrote {} as {} said", record.key().name.as_str(), record.device());
        Ok(said)
    }

    /// The contents `sha256`, which the gateway holds as it holds a record naming them.
    fn contents(&self, sha256: Sha256) -> Result<Vec<u8>, String> {
        let (mut file, size) = (self.gateway.contents.read(&sha256))
            .map_err(|error| format!("couldn't read the contents {sha256}: {error}"))?
            .ok_or_else(|| format!("the contents {sha256} went with a later record"))?;
        let mut contents = Vec::with_capacity(usize::try_from(size).unwrap_or(0));
        file.read_to_end(&mut contents)
            .map_err(|error| format!("couldn't read the contents {sha256}: {error}"))?;
        Ok(contents)
    }
}

/// Waits for `nudged` to fall quiet for [`SETTLE`], or [`MOST_SETTLE`] at most.
fn settle(nudged: &Receiver<()>) {
    let start = Instant::now();
    while start.elapsed() < MOST_SETTLE {
        match nudged.recv_timeout(SETTLE) {
            Ok(()) => {}
            Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => return,
        }
    }
}
