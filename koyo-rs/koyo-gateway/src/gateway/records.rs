//! Changes to the pool's records (`docs/hosts.md` 5.2), under the pool's lock, so a record is
//! taken only from a device the pool holds as it's taken, and a device removed takes its records
//! with it at once.
//!
//! Records come from three places: an exchange's peer ([`Gateway::take_records`]), this
//! user's processes on the local socket and the gateway's own keeping of the harnesses' files
//! ([`Gateway::write_records`], many at once), and a fetch whose contents came
//! ([`Gateway::arrived`]). Each is taken as `Gateway::take` says: only where its device
//! signed it and is a member, and only if newer than the one held of its key; merged into a copy
//! of the records, whose kinds it changed are saved, each kind's file whole (`record_files`), and
//! only then held, so the records held are the records saved;
//! the contents no record names any more deleted; the followers told, in the order the records
//! were taken; then what was taken is passed on to every exchange whose peer keeps records but
//! the one it came on. A record whose contents this gateway lacks waits for them,
//! held by nothing, while they're fetched (`fetch`), so a gateway that holds a record has its
//! contents.
//!
//! A device removed from the pool takes its records with it: every gateway drops them as it
//! hears of the removal, and refuses them from then on, so the copies still agree, and the word
//! of a device that may be lost or no longer trusted, which may name a file that runs code or a
//! token, stops counting as its key stops being admitted. Its keys are then unsaid until a
//! device writes them again. The pool's accounts and the account in use are the pool's, whoever
//! wrote them: the device that removes another first writes them anew as its own
//! ([`Gateway::inherit`]), so they outlive the device that added them.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::io;

use crossbeam_channel::Receiver;
use koyo_gateway_control::kinds::{ACCOUNT, ACCOUNT_IN_USE};
use koyo_gateway_control::records::Change;
use koyo_gateway_control::{DeviceId, Key, Kind, Pool, Record, Records, Sha256, Value};
use koyo_pool_api::failure::{ErrorCode, Failure};

use super::{Gateway, Held};
use crate::contents::Whole;
use crate::fetch::{self, Pending};
use crate::following::{Client, Followed};
use crate::record_files;

/// The kinds of record the device that removes another takes over from it: the pool's accounts
/// and the account in use.
const INHERITED: [Kind; 2] = [ACCOUNT, ACCOUNT_IN_USE];

/// A record this device writes ([`Gateway::write_records`]): of `key`, saying `value`, whose
/// contents, if it names any, are `contents`, as of when it `changed` (now for `None`), over
/// what `over` says.
pub struct Writing {
    pub key: Key,
    pub value: Value,
    pub contents: Option<Whole>,
    pub changed: Option<u64>,
    pub over: Over,
}

/// What a [`Writing`] is written over.
pub enum Over {
    /// Whatever record of its key is held.
    Held,
    /// Only the record of its key its writer saw held, `None` for none, with no newer one
    /// waiting for its contents: if the gateway took or awaits another since, it's left out, for
    /// the writer to decide again from the one it takes.
    Seen(Option<Record>),
}

/// Whether the pool admits `record`: its device a member, and its signature that device's.
fn admitted(pool: &Pool, record: &Record) -> bool {
    let device = record.device();
    if !pool.is_member(&device) {
        log::warn!("refused a record of {} by {device}, which isn't in the pool", record.key());
        return false;
    }
    if !record.holds() {
        log::warn!("refused a record of {} that {device} didn't sign", record.key());
        return false;
    }
    true
}

impl Gateway {
    /// Runs `with` on the records waiting for their contents, under the pool's lock.
    pub fn held_pending<T>(&self, with: impl FnOnce(&mut Pending) -> T) -> T {
        with(&mut self.held.lock().pending)
    }

    /// Every record held.
    pub fn records(&self) -> Vec<Record> {
        self.held.lock().records.iter().cloned().collect()
    }

    /// The records of `kind` held.
    pub fn records_of(&self, kind: &Kind) -> Vec<Record> {
        self.held.lock().records.of_kind(kind).cloned().collect()
    }

    /// Follows the records of `kinds` for `client`, a local client, from now on (`following`):
    /// those held now, read under the lock every change is made under, so none comes between.
    pub fn follow_records_for(&self, kinds: BTreeSet<Kind>, client: Client) {
        let held = self.held.lock();
        let now = (kinds.iter())
            .flat_map(|kind| held.records.of_kind(kind).cloned())
            .collect();
        self.following.follow(kinds, client, now);
    }

    /// Follows the records of `kinds` for a thread of the gateway's own (`following`): those
    /// held now, and each change from now on, read and begun under the lock every change is made
    /// under, so none comes between.
    pub fn follow_records(&self, kinds: BTreeSet<Kind>) -> (Vec<Record>, Receiver<Followed>) {
        let held = self.held.lock();
        let now = (kinds.iter())
            .flat_map(|kind| held.records.of_kind(kind).cloned())
            .collect();
        (now, self.following.hear(kinds))
    }

    /// Takes in the records an exchange with `from` sent; those whose contents this gateway lacks
    /// wait while a fetch from `from` brings them.
    pub fn take_records(self: &Arc<Self>, from: DeviceId, records: Vec<Record>) -> io::Result<()> {
        let (taken, start) = {
            let mut held = self.held.lock();
            let held = &mut *held;
            let mut start = false;
            let mut here = Vec::with_capacity(records.len());
            for record in records {
                match record.value().contents() {
                    Some(sha256) if !held.records.names(&sha256) => {
                        if held.records.is_newer(&record) && admitted(&held.pool, &record) {
                            start |= held.pending.offer(record, sha256, from);
                        }
                    }
                    _ => here.push(record),
                }
            }
            (self.take(held, here)?, start)
        };
        self.pass_on(Some(from), &taken);
        if start {
            fetch::start(self, from);
        }
        Ok(())
    }

    /// Writes this device's records `writings`, together: each stamped later than any record of
    /// its key this gateway knows of, so it wins over what it holds, unless the record held of
    /// the key says its value already, which it keeps, or isn't the one it's written over; all
    /// saved at once and passed on at once. The record of each key held now, in the order
    /// written.
    pub fn write_records(self: &Arc<Self>, writings: Vec<Writing>) -> Result<Vec<Record>, Failure> {
        let (held_now, taken) = {
            let mut held = self.held.lock();
            let held = &mut *held;
            let mut keys = Vec::with_capacity(writings.len());
            let mut placed = BTreeSet::new();
            let mut written = Vec::new();
            for writing in writings {
                if let (Some(whole), Some(sha256)) = (writing.contents, writing.value.contents()) {
                    if let Err(error) = self.contents.place(whole, &sha256) {
                        self.delete_unnamed(held, &placed);
                        let failure = format!("Couldn't keep contents: {error}");
                        return Err(Failure::new(ErrorCode::NotSaved, failure));
                    }
                    placed.insert(sha256);
                }
                keys.push(writing.key.clone());
                let said = held.records.get(&writing.key);
                let moved = match &writing.over {
                    Over::Held => false,
                    Over::Seen(seen) => {
                        said != seen.as_ref() || held.pending.get(&writing.key).is_some()
                    }
                };
                if moved || said.is_some_and(|record| *record.value() == writing.value) {
                    continue;
                }
                let known = [said, held.pending.get(&writing.key)];
                let after = known.into_iter().flatten().map(Record::at).max();
                let (key, value) = (writing.key, writing.value);
                written.push(Record::written(&self.key, key, value, writing.changed, after));
            }
            let taken = self.take(held, written);
            self.delete_unnamed(held, &placed);
            let taken = taken.map_err(|error| {
                Failure::new(ErrorCode::NotSaved, format!("Couldn't save the records: {error}"))
            })?;
            let held_now = (keys.iter())
                .map(|key| held.records.get(key).cloned())
                .collect::<Option<Vec<Record>>>()
                .ok_or_else(|| {
                    let unheld = "This device isn't in the pool, so writes nothing.";
                    Failure::new(ErrorCode::Internal, unheld)
                })?;
            (held_now, taken)
        };
        self.pass_on(None, &taken);
        Ok(held_now)
    }

    /// Deletes those of the contents `placed` that no record `held` names.
    fn delete_unnamed(&self, held: &Held, placed: &BTreeSet<Sha256>) {
        let unnamed: Vec<Sha256> = (placed.iter())
            .filter(|sha256| !held.records.names(sha256))
            .copied()
            .collect();
        self.contents.delete(&unnamed);
    }

    /// The contents `came`, each fetched from `from` whole: they're put in place, and the
    /// records waiting for them taken, together. Contents that can't be put in place are
    /// fetched again.
    pub fn arrived(self: &Arc<Self>, from: DeviceId, came: Vec<(Sha256, Whole)>) -> io::Result<()> {
        let (taken, placing) = {
            let mut held = self.held.lock();
            let held = &mut *held;
            let mut placed = BTreeSet::new();
            let mut waited = Vec::new();
            let mut placing = Ok(());
            for (sha256, whole) in came {
                let waiting = held.pending.came(sha256);
                match self.contents.place(whole, &sha256) {
                    Ok(()) => {
                        placed.insert(sha256);
                        waited.extend(waiting);
                    }
                    Err(error) => placing = Err(error),
                }
            }
            let taken = self.take(held, waited);
            self.delete_unnamed(held, &placed);
            (taken?, placing)
        };
        self.pass_on(Some(from), &taken);
        placing
    }

    /// Takes over, as this device's own, the records of the [`INHERITED`] kinds the devices
    /// `removed` wrote, before their records are dropped: each written anew saying the same,
    /// later than any record of its key this gateway knows of. What was taken, to pass on.
    pub(super) fn inherit(&self, held: &mut Held, removed: &[DeviceId]) -> Vec<Record> {
        let theirs = (held.records.iter()).filter(|record| {
            removed.contains(&record.device()) && INHERITED.contains(&record.key().kind)
        });
        let written = theirs
            .map(|record| {
                let known = [Some(record), held.pending.get(record.key())];
                let after = known.into_iter().flatten().map(Record::at).max();
                let (key, value) = (record.key().clone(), record.value().clone());
                Record::written(&self.key, key, value, None, after)
            })
            .collect();
        self.take(held, written).unwrap_or_else(|error| {
            log::error!("couldn't take over the accounts of the devices removed: {error}");
            Vec::new()
        })
    }

    /// Drops the records of the devices the pool `held` no longer holds as members.
    pub(super) fn drop_removed(&self, held: &mut Held) {
        let mut next = held.records.clone();
        let pool = &held.pool;
        let change = next.keep(&|device| pool.is_member(device));
        if let Err(error) = self.hold(held, next, change) {
            log::error!("couldn't drop the records of the devices removed: {error}");
        }
    }

    /// Takes into `held` each of `records` the pool admits that is newer than the one held of its
    /// key: what was taken.
    fn take(&self, held: &mut Held, records: Vec<Record>) -> io::Result<Vec<Record>> {
        if !records.iter().any(|record| held.records.is_newer(record)) {
            return Ok(Vec::new());
        }
        let mut next = held.records.clone();
        let pool = &held.pool;
        let change = next.merge(records, &|record| admitted(pool, record));
        self.hold(held, next, change)
    }

    /// Holds `next`, which is `change` from the records `held` holds, once it's saved: deletes
    /// the contents it no longer names, tells the followers, and lets go of what waits for a
    /// record no newer than one held. What was taken.
    fn hold(&self, held: &mut Held, next: Records, change: Change) -> io::Result<Vec<Record>> {
        if !change.is_empty() {
            let kinds = (change.taken.iter().map(|record| &record.key().kind))
                .chain(change.dropped.iter().map(|key| &key.kind))
                .collect();
            record_files::save(&self.config.dir.records(), &next, &kinds)?;
            held.records = next;
            self.contents.delete(&change.unnamed);
            self.following.changed(&change.taken, &change.dropped);
        }
        let pool = &held.pool;
        (held.pending).settle(&held.records, &|device| pool.is_member(device));
        Ok(change.taken)
    }

    /// Passes the records `taken` on to every exchange whose peer keeps them but `from`'s.
    pub(super) fn pass_on(&self, from: Option<DeviceId>, taken: &[Record]) {
        self.peers.send_records(taken, from);
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use koyo_gateway_control::Bytes;

    use super::*;
    use crate::config::NetworkKind;
    use crate::net;

    fn writing(key: &Key, text: &str, over: Over) -> Writing {
        Writing {
            key: key.clone(),
            value: Value::Bytes(Bytes::try_from(text.as_bytes().to_vec()).unwrap()),
            contents: None,
            changed: None,
            over,
        }
    }

    #[test]
    fn a_write_over_the_record_its_writer_saw_is_left_out_once_another_was_taken() {
        let root = Path::new(env!("KOYO_TARGET_DIR"))
            .join("tgw")
            .join(std::process::id().to_string());
        let _ = std::fs::remove_dir_all(&root);
        let gateway = Gateway::in_process(&root, "alpha", net::open(NetworkKind::Loopback), None);
        gateway.see_self(None);
        let key = Key {
            kind: "file".parse().unwrap(),
            name: "claude/CLAUDE.md".parse().unwrap(),
        };
        let first = gateway.write_records(vec![writing(&key, "first", Over::Seen(None))]);
        let first = first.unwrap().remove(0);
        let later = gateway.write_records(vec![writing(&key, "later", Over::Held)]);
        let later = later.unwrap().remove(0);
        let stale = writing(&key, "stale", Over::Seen(Some(first)));
        let held = gateway.write_records(vec![stale]).unwrap();
        let kept = std::slice::from_ref(&later);
        assert_eq!(held, kept, "a write over a record no longer held went in");
        let after = writing(&key, "after", Over::Seen(Some(later.clone())));
        let held = gateway.write_records(vec![after]).unwrap().remove(0);
        assert!(held.at() > later.at() && held.value() != later.value());
        let _ = std::fs::remove_dir_all(&root);
    }
}
