//! What a device keeps on disk as JSON, a gateway's copy of the pool and its settings, a phone's
//! last pool read: each file replaced whole, so a crash leaves the file before or the file after
//! and never half of one, and readable by its user alone.

use std::fs::{self, OpenOptions};
use std::io::{self, ErrorKind, Write as _};
use std::os::unix::fs::OpenOptionsExt as _;
use std::path::Path;

use serde::Serialize;
use serde::de::DeserializeOwned;

/// What the file at `path` holds; the default when there's no file.
pub fn load<T: DeserializeOwned + Default>(path: &Path) -> io::Result<T> {
    match fs::read_to_string(path) {
        Ok(text) => serde_json::from_str(&text).map_err(|error| {
            io::Error::new(
                ErrorKind::InvalidData,
                format!("{} doesn't read: {error}", path.display()),
            )
        }),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(T::default()),
        Err(error) => Err(error),
    }
}

/// Removes the file at `path`, if there is one.
pub fn remove(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(error) if error.kind() != ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

/// Writes `value` beside `path`, readable by its user alone, and moves it into place.
pub fn save<T: Serialize>(path: &Path, value: &T) -> io::Result<()> {
    let text = serde_json::to_string_pretty(value).map_err(io::Error::other)?;
    let fresh = path.with_extension("json.new");
    let mut file = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(&fresh)?;
    file.write_all(text.as_bytes())?;
    file.sync_all()?;
    fs::rename(&fresh, path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Entry, KeyPair, Pool, Signer as _};

    #[test]
    fn a_saved_pool_loads_back_and_no_file_is_an_empty_pool() {
        let root = std::env::temp_dir().join(format!("koyo-gateway-store-{}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        let path = root.join("pool.json");
        let missing: Pool = load(&path).unwrap();
        let key = KeyPair::from_seed(&[7; 32]).unwrap();
        let address = Some("100.64.0.1:6278".parse().unwrap());
        let described = crate::pool::tests::describing("studio", address, crate::System::Linux);
        let entry = Entry::signed(&key, described, 7);
        let mut pool = Pool::of_one(key.device(), entry);
        let mut removed = pool.clone();
        assert!(!removed.remove(key.device()).unwrap().is_empty());
        save(&path, &removed).unwrap();
        let loaded: Pool = load(&path).unwrap();
        save(&path, &pool).unwrap();
        pool = load(&path).unwrap();
        let _ = fs::remove_dir_all(&root);
        assert!(missing.is_empty());
        assert_eq!(loaded, removed);
        assert!(
            pool.member(&key.device())
                .is_some_and(|entry| entry.holds_for(&key.device(), &|_| true))
        );
    }
}
