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
//! write is whole, written beside the record and moved into place.

use std::fs::File;
use std::io;
use std::path::Path;

use koyo_gateway_control::{DeviceId, kept};
use koyo_workspace_control::WorktreeId;
use serde::{Deserialize, Serialize};

use crate::store::minted;

/// The file in a checkout's git folder that holds Koyo's record of it.
const FILE: &str = "koyo-worktree.json";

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

/// The record of the checkout whose git folder is `git_dir`: the one there, or, with no record
/// there yet, one minted now and recorded, current, under the record's lock, so two services
/// that list a new checkout at once give it one id.
pub fn read_or_mint(git_dir: &Path) -> io::Result<Record> {
    let _held = held(git_dir)?;
    let path = git_dir.join(FILE);
    if let Some(record) = kept::load::<Option<Record>>(&path)? {
        return Ok(record);
    }
    let record = Record::minted();
    kept::save(&path, &record)?;
    Ok(record)
}

/// The record of the checkout whose git folder is `git_dir`, if it has one: none is minted.
pub fn existing(git_dir: &Path) -> io::Result<Option<Record>> {
    let _held = held(git_dir)?;
    kept::load(&git_dir.join(FILE))
}

/// Records `record` for the checkout whose git folder is `git_dir`, whatever was there: a
/// checkout a move brings takes the id the move brings.
pub fn bring(git_dir: &Path, record: &Record) -> io::Result<()> {
    let _held = held(git_dir)?;
    kept::save(&git_dir.join(FILE), record)
}

/// Changes the record of the checkout whose git folder is `git_dir` as `change` does, minting
/// one first when there's none, all under the record's lock.
pub fn update(git_dir: &Path, change: impl FnOnce(&mut Record)) -> io::Result<Record> {
    let _held = held(git_dir)?;
    let path = git_dir.join(FILE);
    let mut record = kept::load::<Option<Record>>(&path)?.unwrap_or_else(Record::minted);
    change(&mut record);
    kept::save(&path, &record)?;
    Ok(record)
}

/// The lock on the record in `git_dir`, taken on the folder that holds it, as the record itself
/// is replaced whole on each write; held until what's returned is dropped.
fn held(git_dir: &Path) -> io::Result<File> {
    let folder = File::open(git_dir)?;
    folder.lock()?;
    Ok(folder)
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::sync::Barrier;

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
                            read_or_mint(&git_dir).map(|record| record.id)
                        })
                    })
                    .collect();
                listing
                    .into_iter()
                    .map(|listed| listed.join().unwrap().unwrap())
                    .collect()
            });
            let kept = existing(&git_dir).unwrap().unwrap().id;
            assert_eq!(ids, [kept.clone(), kept], "round {round}");
        }
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_record_from_before_moves_is_of_a_current_worktree_that_never_moved() {
        let root = Path::new(env!("KOYO_TARGET_DIR"))
            .join("ws-record-old")
            .join(std::process::id().to_string());
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        fs::write(root.join(FILE), r#"{"id": "1111"}"#).unwrap();
        let record = existing(&root).unwrap();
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
