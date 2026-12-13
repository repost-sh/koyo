//! Koyo's record of each checkout, kept with the checkout (`docs/hosts.md` 3.2): a JSON object in
//! the checkout's own git folder (`koyo_git::git_dir`), holding the id the host gave it, whether
//! the worktree is current on this host or parked here, how many times it moved between hosts,
//! and which other hosts hold a parked copy of it. Git leaves the file alone, keeps it through
//! `git worktree move` and removes it with the worktree, so the record goes wherever the checkout
//! goes and no further: a checkout made again in a folder has no record there, and gets an id of
//! its own. A checkout a move brings is recorded with the id the move brings, and the hosts the
//! move says hold a parked copy.
//!
//! Every workspace service on the Mac that lists a checkout reads the same record, Koyo's and
//! Koyo Dev's each from its own data folder, so a record is read and written only while its
//! folder is locked (`File::lock`), which holds between processes as between threads, and each
//! write is whole, written beside the record and moved into place. A checkout in a container is
//! listed by the server's service alone, which reads and writes its record through Incus
//! (`docs/cloud.md` C8) under a lock of its own for that container, each write as whole as here:
//! written beside the record, then moved over it by one `mv` there.

use std::collections::HashMap;
use std::fs::File;
use std::io::{self, Read as _};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use koyo_gateway_control::{DeviceId, kept};
use koyo_place::{Config, Container, Exec, Place, Run};
use koyo_workspace_control::WorktreeId;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};

use crate::store::minted;

/// The file in a checkout's git folder that holds Koyo's record of it.
const FILE: &str = "koyo-worktree.json";

/// The file beside it each write is written to, then moved over it, as `kept::save` names it.
const BESIDE: &str = "koyo-worktree.json.new";

/// Koyo's record of a checkout.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Record {
    pub id: WorktreeId,
    /// Whether the work is current here or parked here; a record from before moves, current.
    #[serde(default)]
    pub state: State,
    /// How many times the worktree moved between hosts; a record from before moves, none.
    #[serde(default)]
    pub moves: u32,
    /// The other hosts that hold a parked copy of the worktree, as moves brought it here
    /// (`docs/hosts.md` 6.5): kept on the copy that's current, and brought by each move to the
    /// host it moves to. A record from before, none.
    #[serde(default)]
    pub parked: Vec<DeviceId>,
}

impl Record {
    /// The record of a checkout listed for the first time: an id minted now, the work current
    /// here, never moved.
    fn minted() -> Record {
        Record {
            id: WorktreeId(minted()),
            state: State::Current,
            moves: 0,
            parked: Vec::new(),
        }
    }
}

/// Where a worktree's work is, of a copy of it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum State {
    /// The work is here: the host lists it.
    #[default]
    Current,
    /// The work left this copy, on `branch`, for another host, or hasn't turned over to it
    /// yet: no client lists it.
    Parked { branch: String },
}

/// Koyo's records of the checkouts the service lists, wherever they are, each read and written
/// under its lock: here, the lock on the folder that holds it (`File::lock`), as every service
/// on the Mac reads the same record; in a container, the service's own lock of that container,
/// held while it reads or writes any record there, as no other service writes one there.
#[derive(Debug, Default)]
pub struct Records {
    /// The lock of each container's records, by the container's name.
    containers: Mutex<HashMap<String, Arc<Mutex<()>>>>,
}

impl Records {
    /// The record of the checkout whose git folder is `git_dir`, in `place`: the one there, or,
    /// with no record there yet, one minted now and recorded, current, under the record's lock,
    /// so two services, or two of this one's threads, that list a new checkout at once give it
    /// one id.
    pub fn read_or_mint(&self, place: &Place, git_dir: &Path) -> io::Result<Record> {
        self.held(place, git_dir, |kept| {
            if let Some(record) = kept.load()? {
                return Ok(record);
            }
            let record = Record::minted();
            kept.save(&record)?;
            Ok(record)
        })
    }

    /// The record of the checkout whose git folder is `git_dir`, in `place`, if it has one: none
    /// is minted.
    pub fn existing(&self, place: &Place, git_dir: &Path) -> io::Result<Option<Record>> {
        self.held(place, git_dir, Kept::load)
    }

    /// Records `record` for the checkout whose git folder is `git_dir`, in `place`, whatever was
    /// there: a checkout a move brings takes the id the move brings.
    pub fn bring(&self, place: &Place, git_dir: &Path, record: &Record) -> io::Result<()> {
        self.held(place, git_dir, |kept| kept.save(record))
    }

    /// Changes the record of the checkout whose git folder is `git_dir`, in `place`, as `change`
    /// does, minting one first when there's none, all under the record's lock.
    pub fn update(
        &self,
        place: &Place,
        git_dir: &Path,
        change: impl FnOnce(&mut Record),
    ) -> io::Result<Record> {
        self.held(place, git_dir, |kept| {
            let mut record = kept.load()?.unwrap_or_else(Record::minted);
            change(&mut record);
            kept.save(&record)?;
            Ok(record)
        })
    }

    /// Does `act` to the record in `git_dir`, in `place`, under its lock, held until it's done.
    fn held<'a, T>(
        &self,
        place: &'a Place,
        git_dir: &Path,
        act: impl FnOnce(&Kept<'a>) -> io::Result<T>,
    ) -> io::Result<T> {
        let kept = Kept {
            place,
            path: git_dir.join(FILE),
        };
        match place {
            Place::Here => {
                let _held = locked(git_dir)?;
                act(&kept)
            }
            Place::Container(container) => {
                let lock = Arc::clone(
                    (self.containers.lock())
                        .entry(container.name().to_owned())
                        .or_default(),
                );
                let _held = lock.lock();
                act(&kept)
            }
        }
    }
}

/// A record where it's kept, each write written whole beside it and moved into place: a file of
/// this machine's; or a container's, read and written through Incus and moved there, `koyo`'s,
/// readable by it alone.
struct Kept<'a> {
    place: &'a Place,
    path: PathBuf,
}

impl Kept<'_> {
    fn load(&self) -> io::Result<Option<Record>> {
        let path = &self.path;
        match self.place {
            Place::Here => kept::load(path),
            Place::Container(container) => {
                let read = (container.read(&path.to_string_lossy())).map_err(io::Error::other)?;
                let parsed = read.map(|bytes| serde_json::from_slice::<Option<Record>>(&bytes));
                let unread = |error: serde_json::Error| {
                    let message = format!("{} doesn't read: {error}", path.display());
                    io::Error::new(io::ErrorKind::InvalidData, message)
                };
                Ok(parsed.transpose().map_err(unread)?.flatten())
            }
        }
    }

    fn save(&self, record: &Record) -> io::Result<()> {
        match self.place {
            Place::Here => kept::save(&self.path, record),
            Place::Container(container) => {
                let text = serde_json::to_string_pretty(record).map_err(io::Error::other)?;
                let beside = self.path.with_file_name(BESIDE).to_string_lossy().into_owned();
                (container.write(&beside, text.as_bytes(), 0o600)).map_err(io::Error::other)?;
                moved(container, &beside, &self.path.to_string_lossy()).inspect_err(|_| {
                    if let Err(error) = container.remove(&beside) {
                        log::warn!("couldn't remove {beside} in {}: {error}", container.name());
                    }
                })
            }
        }
    }
}

/// Moves the file `from` over `to` in `container`, both in one folder, with one `mv` there: a
/// rename, so `to` holds what it held or all of `from`, never part of it.
fn moved(container: &Container, from: &str, to: &str) -> io::Result<()> {
    let argv = ["mv", "-f", "--", from, to].map(str::to_owned);
    let exec = Exec {
        argv: &argv,
        cwd: "/",
        environment: &Config::new(),
    };
    let Run {
        stdin,
        stdout,
        mut stderr,
        process,
    } = container.run(&exec).map_err(io::Error::other)?;
    drop((stdin, stdout));
    let mut said = Vec::new();
    stderr.read_to_end(&mut said)?;
    match process.wait().map_err(io::Error::other)? {
        0 => Ok(()),
        status => Err(io::Error::other(format!(
            "Couldn't move {from} over {to}: mv ended {status}: {}",
            String::from_utf8_lossy(&said).trim()
        ))),
    }
}

/// The lock on the record in `git_dir`, here, taken on the folder that holds it, as the record
/// itself is replaced whole on each write; held until what's returned is dropped.
fn locked(git_dir: &Path) -> io::Result<File> {
    let folder = File::open(git_dir)?;
    folder.lock()?;
    Ok(folder)
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::sync::Barrier;

    use koyo_incus::testing::Standin;
    use koyo_place::testing::ran;

    use super::*;

    #[test]
    fn two_services_listing_a_new_checkout_at_once_give_it_one_id() {
        let root = Path::new(env!("KOYO_TARGET_DIR"))
            .join("ws-record")
            .join(std::process::id().to_string());
        let _ = fs::remove_dir_all(&root);
        for round in 0..10 {
            let git_dir = root.join(round.to_string());
            fs::create_dir_all(&git_dir).unwrap();
            let at_once = Barrier::new(2);
            let ids: Vec<WorktreeId> = std::thread::scope(|scope| {
                let listing: Vec<_> = (0..2)
                    .map(|_| {
                        scope.spawn(|| {
                            at_once.wait();
                            let service = Records::default();
                            (service.read_or_mint(&Place::Here, &git_dir)).map(|record| record.id)
                        })
                    })
                    .collect();
                listing
                    .into_iter()
                    .map(|listed| listed.join().unwrap().unwrap())
                    .collect()
            });
            let kept = (Records::default().existing(&Place::Here, &git_dir))
                .unwrap()
                .unwrap()
                .id;
            assert_eq!(ids, [kept.clone(), kept], "round {round}");
        }
        let _ = fs::remove_dir_all(&root);
    }

    /// A stand-in Incus that runs each exec here, and the place of its container `web`'s
    /// checkout, which is there.
    fn contained(name: &str) -> (Standin, Place, PathBuf) {
        let standin = Standin::here(name).unwrap();
        let root = standin.socket.with_file_name("layout");
        let layout = koyo_place::Layout {
            work: root.join("work").to_str().unwrap().to_owned(),
            home: root.join("home").to_str().unwrap().to_owned(),
            doors: None,
        };
        let checkout = root.join("work").join("web");
        fs::create_dir_all(&layout.home).unwrap();
        let place = koyo_place::Places::new(standin.client(), layout).of(&checkout);
        if let Place::Container(container) = &place {
            container.make_records().unwrap();
        }
        (standin, place, checkout)
    }

    #[test]
    fn a_new_checkout_in_a_container_listed_twice_at_once_gets_one_id() {
        let (standin, place, checkout) = contained("ws-record-container");
        let service = Records::default();
        for round in 0..10 {
            let git_dir = checkout.join(round.to_string());
            fs::create_dir_all(&git_dir).unwrap();
            let at_once = Barrier::new(2);
            let ids: Vec<WorktreeId> = std::thread::scope(|scope| {
                let listing: Vec<_> = (0..2)
                    .map(|_| {
                        scope.spawn(|| {
                            at_once.wait();
                            (service.read_or_mint(&place, &git_dir)).map(|record| record.id)
                        })
                    })
                    .collect();
                listing
                    .into_iter()
                    .map(|listed| listed.join().unwrap().unwrap())
                    .collect()
            });
            let kept = service.existing(&place, &git_dir).unwrap().unwrap().id;
            assert_eq!(ids, [kept.clone(), kept], "round {round}");
        }
        let moved: Vec<_> = (ran(&standin).into_iter())
            .map(|ran| ran.program[0].clone())
            .collect();
        assert_eq!(moved, ["mv"; 10]);
    }

    #[test]
    fn a_record_in_a_container_is_written_beside_it_and_moved_over_it_whole() {
        let (standin, place, checkout) = contained("ws-record-whole");
        let git_dir = checkout.join("git");
        fs::create_dir_all(&git_dir).unwrap();
        let records = Records::default();
        let minted = records.read_or_mint(&place, &git_dir).unwrap();
        let parked = State::Parked {
            branch: "main".into(),
        };
        records.update(&place, &git_dir, |record| record.state = parked.clone()).unwrap();

        let kept: Record = serde_json::from_slice(&fs::read(git_dir.join(FILE)).unwrap()).unwrap();
        assert_eq!((kept.id, kept.state), (minted.id, parked));
        let left: Vec<_> = (fs::read_dir(&git_dir).unwrap())
            .map(|entry| entry.unwrap().file_name())
            .collect();
        assert_eq!(left, [FILE]);
        let [record, beside] =
            [FILE, BESIDE].map(|name| git_dir.join(name).to_str().unwrap().to_owned());
        let execs = ran(&standin);
        let given: Vec<_> = execs.iter().filter_map(|ran| ran.given.clone()).collect();
        let written: Vec<_> = (standin.requests().into_iter())
            .filter(|request| {
                request.method == "POST" && request.header("X-Incus-type") == Some("file")
            })
            .map(|request| request.query("path").unwrap())
            .filter(|path| !given.contains(path))
            .collect();
        assert_eq!(written, [beside.clone(), beside.clone()]);
        let mv = ["mv", "-f", "--", &beside, &record].map(str::to_owned).to_vec();
        let moved: Vec<_> = (execs.into_iter())
            .map(|ran| (ran.program, ran.exec.cwd, ran.exec.user, ran.exec.group))
            .collect();
        assert_eq!(moved, vec![(mv, "/".to_owned(), 1000, 1000); 2]);
    }

    /// The record's place taken by a folder that holds one of the name of the file written beside
    /// it, which `mv` won't put a file over: the move fails, and the file beside it is removed.
    #[test]
    fn a_record_in_a_container_that_cant_be_moved_into_place_leaves_nothing_beside_it() {
        let (standin, place, checkout) = contained("ws-record-unmoved");
        let git_dir = checkout.join("git");
        fs::create_dir_all(git_dir.join(FILE).join(BESIDE)).unwrap();
        let unmoved = Records::default().bring(&place, &git_dir, &Record::minted()).unwrap_err();
        assert!(unmoved.to_string().contains("mv ended 1"), "{unmoved}");
        let beside = git_dir.join(BESIDE);
        assert!(!beside.exists());
        let removed = (standin.requests().into_iter())
            .find(|request| request.method == "DELETE")
            .unwrap();
        assert_eq!(removed.query("path").as_deref(), beside.to_str());
    }

    #[test]
    fn a_record_from_before_moves_is_of_a_current_worktree_that_never_moved() {
        let root = Path::new(env!("KOYO_TARGET_DIR"))
            .join("ws-record-old")
            .join(std::process::id().to_string());
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        fs::write(root.join(FILE), r#"{"id": "1111"}"#).unwrap();
        let record = Records::default().existing(&Place::Here, &root).unwrap();
        let _ = fs::remove_dir_all(&root);
        let current = Record {
            id: WorktreeId("1111".into()),
            state: State::Current,
            moves: 0,
            parked: Vec::new(),
        };
        assert_eq!(record, Some(current));
    }
}
