//! The pool's records as the gateway keeps them (`GatewayDir::records`): a file for each kind,
//! the records of that kind, each saved whole, so a change saves the kinds it changed and leaves
//! the others' files alone. A file is named by its kind's bytes in hex, as a kind is any text a
//! device writes.

use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};

use koyo_gateway_control::{Kind, Record, Records, kept};

/// Every kind's records the folder `dir` keeps: none with no folder.
pub fn load(dir: &Path) -> io::Result<Records> {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Records::default()),
        Err(error) => return Err(error),
    };
    let mut records = Vec::new();
    for entry in entries {
        let path = entry?.path();
        if path.extension().is_some_and(|extension| extension == "json") {
            records.extend(kept::load::<Vec<Record>>(&path)?);
        }
    }
    Ok(Records::from(records))
}

/// Saves into the folder `dir` the records of each of `kinds` that `records` holds, each kind's
/// file whole; a kind it holds none of has no file.
pub fn save(dir: &Path, records: &Records, kinds: &BTreeSet<&Kind>) -> io::Result<()> {
    fs::create_dir_all(dir)?;
    for kind in kinds {
        let path = file(dir, kind);
        let of_kind: Vec<&Record> = records.of_kind(kind).collect();
        if !of_kind.is_empty() {
            kept::save(&path, &of_kind)?;
            continue;
        }
        match fs::remove_file(&path) {
            Err(error) if error.kind() != ErrorKind::NotFound => return Err(error),
            _ => {}
        }
    }
    Ok(())
}

/// The file of `kind`'s records in the folder `dir`.
fn file(dir: &Path, kind: &Kind) -> PathBuf {
    let mut name = String::with_capacity(kind.as_str().len() * 2 + 5);
    for byte in kind.as_str().bytes() {
        let _ = write!(name, "{byte:02x}");
    }
    name.push_str(".json");
    dir.join(name)
}

#[cfg(test)]
mod tests {
    use koyo_gateway_control::kinds::{ACCOUNT, FILE};
    use koyo_gateway_control::{Bytes, Key, KeyPair, Value};

    use super::*;

    #[test]
    fn each_kind_is_kept_apart_and_reads_back_whole() {
        let dir = Path::new(env!("KOYO_TARGET_DIR"))
            .join("record-files")
            .join(std::process::id().to_string());
        let _ = fs::remove_dir_all(&dir);
        let signer = KeyPair::from_seed(&[3; 32]).unwrap();
        let record = |kind: &Kind, name: &str| {
            let key = Key {
                kind: kind.clone(),
                name: name.parse().unwrap(),
            };
            let value = Value::Bytes(Bytes::try_from(b"{}".to_vec()).unwrap());
            Record::signed(&signer, key, value, 1)
        };
        let mut records = Records::default();
        records.merge([record(&FILE, "claude/CLAUDE.md"), record(&ACCOUNT, "a/")], &|_| true);
        assert_eq!(load(&dir).unwrap(), Records::default(), "no folder is no records");
        save(&dir, &records, &BTreeSet::from([&FILE, &ACCOUNT])).unwrap();
        assert!(dir.join("66696c65.json").is_file());
        assert_eq!(load(&dir).unwrap(), records);
        let only_files: Records = Records::from(vec![record(&FILE, "claude/CLAUDE.md")]);
        save(&dir, &only_files, &BTreeSet::from([&ACCOUNT])).unwrap();
        assert_eq!(load(&dir).unwrap(), only_files, "a kind with no records has no file");
        let _ = fs::remove_dir_all(&dir);
    }
}
