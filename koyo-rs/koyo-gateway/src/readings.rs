//! The usage of the pool's Claude accounts as this device's chats hear it: the agent host keeps
//! the newest reading each account's chats here gave, stamped with when it heard it, in a file of
//! its folder (`koyo_daemon::agent_host::readings_file`), and the gateway's process records each
//! as the account's record of its usage (`koyo_accounts::pool`), on a thread of its own, as the
//! file and the pool's records of the accounts and their usage change. A reading is recorded only
//! for an account the pool has, only where it was heard after the account's record of its usage
//! was written and says more than it (`PoolUsage::says_more_than`), and stamped with when it was
//! heard, so of the readings the devices record, the newest wins. It's decided and recorded
//! knowing the models the record knew of each limit of some models alone (`PoolUsage::knowing`),
//! so a name a reply said isn't lost to a later one, of any device's chats, that doesn't say it.
//! It's written over the record it was decided from alone: one taken meanwhile, from this device
//! or another, is decided from again. So a chat's usage reaches every device from the device it
//! runs on, whether or not a window watches it. The gateway reads the file as the pool's records
//! say a reading, and knows nothing of the agent host's protocol.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crossbeam_channel::{Receiver, select};
use koyo_accounts::pool::{Email, PoolUsage, SetupToken};
use koyo_daemon::agent_host;
use koyo_gateway_control::kinds::{ACCOUNT, USAGE};
use koyo_gateway_control::{Bytes, Followed, Key, Record, Value, kept};

use crate::following::HeldRecords;
use crate::gateway::{Gateway, Over, Writing};
use crate::watch::{Changed, Watch, settle};

/// Records the readings the agent host of the gateway's data folder keeps, for as long as the
/// gateway runs.
///
/// # Errors
/// The file can't be watched, or the thread can't start.
pub fn start(gateway: &Arc<Gateway>) -> std::io::Result<()> {
    let root = gateway.config.dir.root();
    let file = agent_host::readings_file(&agent_host::dir(root.parent().unwrap_or(root)));
    let (changes, seen) = crossbeam_channel::unbounded();
    let watch = Watch::new(changes).map_err(std::io::Error::other)?;
    let (held, followed) = HeldRecords::follow(gateway, &[ACCOUNT, USAGE]);
    let recording = Recording {
        gateway: Arc::clone(gateway),
        file,
        held,
        watch,
        heard: BTreeMap::new(),
    };
    koyo_daemon::spawn("gateway-readings", move || recording.run(&followed, &seen))
}

/// The thread that records the readings.
struct Recording {
    gateway: Arc<Gateway>,
    /// The agent host's file of them.
    file: PathBuf,
    /// The pool's records of the accounts and their usage, as the gateway holds them.
    held: HeldRecords,
    watch: Watch,
    /// What the file said at the last look.
    heard: BTreeMap<Email, PoolUsage>,
}

impl Recording {
    /// Records what the file says, and again each time it or the records change.
    fn run(mut self, followed: &Receiver<Followed>, seen: &Receiver<Changed>) {
        self.look();
        loop {
            self.record();
            select! {
                recv(followed) -> change => {
                    let Ok(change) = change else {
                        break;
                    };
                    self.held.take(change, followed);
                }
                recv(seen) -> first => {
                    let Ok(first) = first else {
                        break;
                    };
                    settle(first, seen);
                    self.look();
                }
            }
        }
        log::warn!("stopped recording the usage this device's chats hear");
    }

    /// Reads the file, then watches it for its next change.
    fn look(&mut self) {
        self.watch.arm(&BTreeSet::from([self.file.clone()]), &BTreeSet::new());
        self.heard = read(&self.file);
    }

    /// Records each reading heard that's to be, together.
    fn record(&self) {
        let writings: Vec<Writing> = (self.heard.iter())
            .filter_map(|(email, reading)| self.writing(email, reading))
            .collect();
        if writings.is_empty() {
            return;
        }
        let count = writings.len();
        match self.gateway.write_records(writings) {
            Ok(_) => log::info!("recorded the usage of {count} accounts this device's chats heard"),
            Err(failure) => log::warn!("couldn't record the usage this device's chats heard: {failure}"),
        }
    }

    /// The record of `email`'s usage saying `reading`, as of when it was heard, over the one
    /// held, knowing the models it knew of each limit of some models alone: none where the pool
    /// hasn't the account, or the reading isn't to be recorded over the one held ([`replaces`]).
    fn writing(&self, email: &Email, reading: &PoolUsage) -> Option<Writing> {
        let name = email.as_str();
        let account = self.held.get(&ACCOUNT, name)?;
        account.value().bytes().and_then(SetupToken::decode)?;
        let heard_at = (reading.measured_at * 1000.) as u64;
        let held = self.held.get(&USAGE, name);
        let last = held.and_then(|held| held.value().bytes()).and_then(PoolUsage::decode);
        let reading = reading.clone().knowing(last.as_ref());
        if held.is_some_and(|held| !replaces(&reading, last.as_ref(), heard_at, held)) {
            return None;
        }
        let value = Bytes::try_from(reading.encode())
            .inspect_err(|error| log::warn!("{email}'s reading can't be recorded: {error}"))
            .ok()?;
        Some(Writing {
            key: Key {
                kind: USAGE,
                name: email.name(),
            },
            value: Value::Bytes(value),
            contents: None,
            changed: Some(heard_at),
            over: Over::Seen(held.cloned()),
        })
    }
}

/// Whether `reading`, heard at `heard_at` (milliseconds since the epoch), is recorded over
/// `held`, the account's record of its usage: heard after it was written, and saying more than
/// `last`, the reading it says, where it says one.
fn replaces(reading: &PoolUsage, last: Option<&PoolUsage>, heard_at: u64, held: &Record) -> bool {
    heard_at > held.at() && last.is_none_or(|last| reading.says_more_than(last))
}

/// The readings the file at `path` holds, by account: none where there's no file, or it doesn't
/// read, which is logged, and none of a name that's no account's.
fn read(path: &Path) -> BTreeMap<Email, PoolUsage> {
    let readings: BTreeMap<String, PoolUsage> = kept::load(path).unwrap_or_else(|error| {
        log::warn!("couldn't read the usage this device's chats heard: {error}");
        BTreeMap::new()
    });
    (readings.into_iter())
        .filter_map(|(name, reading)| Some((Email::named(&name)?, reading)))
        .collect()
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use koyo_accounts::pool::{Scope, Window};

    use super::*;

    #[test]
    fn the_file_reads_as_the_agent_host_keeps_it() {
        let kept = Path::new(env!("KOYO_CHECKOUT"))
            .join("koyo-js/koyo-agent-host/test/fixtures/readings.json");
        let anas = PoolUsage {
            measured_at: 1_794_398_400.,
            five_hour: Some(Window {
                utilization: 0.31,
                resets_at: 1_794_427_200.,
            }),
            seven_day: Some(Window {
                utilization: 0.82,
                resets_at: 1_794_729_600.,
            }),
            scopes: vec![
                Scope {
                    id: "264d05e766ec".into(),
                    window: Window {
                        utilization: 0.57,
                        resets_at: 1_798_099_200.,
                    },
                    models: BTreeSet::from(["Fable 5.2".into()]),
                },
                Scope {
                    id: "9f1c2a7b3e44".into(),
                    window: Window {
                        utilization: 1.,
                        resets_at: 1_798_704_000.,
                    },
                    models: BTreeSet::new(),
                },
            ],
        };
        let ana = Email::new("ana@example.com").unwrap();
        assert_eq!(read(&kept), BTreeMap::from([(ana, anas)]));
        assert_eq!(read(Path::new("/not/here/readings.json")), BTreeMap::new());
    }
}
