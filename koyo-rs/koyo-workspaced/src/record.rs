//! Koyo's record of each checkout, kept with the checkout (`docs/hosts.md` 3.2): a JSON object in
//! the checkout's own git folder (`koyo_git::git_dir`), holding the id the host gave it. Git
//! leaves the file alone, keeps it through `git worktree move` and removes it with the worktree,
//! so the id goes wherever the checkout goes and no further: a checkout made again in a folder
//! has no record there, and gets an id of its own.
//!
//! Every workspace service on the Mac that lists a checkout reads the same record, Koyo's and
//! Koyo Dev's each from its own data folder, so a record is read and written only while its
//! folder is locked (`File::lock`), which holds between processes as between threads, and each
//! write is whole, written beside the record and moved into place.

use std::fs::File;
use std::io;
use std::path::Path;

use koyo_workspace_control::WorktreeId;
use serde::{Deserialize, Serialize};

use crate::store::{minted, read, write};

/// The file in a checkout's git folder that holds Koyo's record of it.
const FILE: &str = "koyo-worktree.json";

/// Koyo's record of a checkout.
#[derive(Serialize, Deserialize)]
struct Record {
    id: WorktreeId,
}

/// The id of the checkout whose git folder is `git_dir`: the one its record holds, or, with no
/// record there yet, one minted now and recorded, under the record's lock, so two services that
/// list a new checkout at once give it one id.
pub fn id(git_dir: &Path) -> io::Result<WorktreeId> {
    let _held = held(git_dir)?;
    let path = git_dir.join(FILE);
    if let Some(record) = read::<Option<Record>>(&path)? {
        return Ok(record.id);
    }
    let record = Record {
        id: WorktreeId(minted()),
    };
    write(&path, &record)?;
    Ok(record.id)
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
                            id(&git_dir)
                        })
                    })
                    .collect();
                listing.into_iter().map(|listed| listed.join().unwrap().unwrap()).collect()
            });
            let kept = read::<Option<Record>>(&git_dir.join(FILE)).unwrap().unwrap().id;
            assert_eq!(ids, [kept.clone(), kept], "round {round}");
        }
        let _ = fs::remove_dir_all(&root);
    }
}
