//! The pool a device keeps in its file (`pool.json`): a gateway's copy and a phone's last read,
//! written with the format it's in. An entry signs the build it was made by since format 2, so
//! a file of an earlier format holds entries no device of this build takes. Its device left that
//! pool as it took this build: the file is set aside, kept for the person to read, and the device
//! starts in no pool, to join one again (`docs/remote.md`).

use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::{Pool, kept};

/// The format a pool's file is written in: 2 since an entry signs its build.
pub const FORMAT: u32 = 2;

/// The pool's file as this build finds it.
#[derive(Debug, PartialEq, Eq)]
pub enum Kept {
    /// The pool it holds, none when there's no file.
    Pool(Pool),
    /// A file of an earlier format, now at this path beside it.
    Earlier(PathBuf),
}

/// What the file at `path` holds. A file of an earlier format is moved aside to `<name>.earlier.json`,
/// replacing one an earlier move left.
///
/// # Errors
/// The file doesn't read, or doesn't move.
pub fn load(path: &Path) -> io::Result<Kept> {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Kept::Pool(Pool::default())),
        Err(error) => return Err(error),
    };
    let written: Format = serde_json::from_str(&text).map_err(|error| unread(path, &error))?;
    if written.format != FORMAT {
        let aside = path.with_extension("earlier.json");
        fs::rename(path, &aside)?;
        return Ok(Kept::Earlier(aside));
    }
    let pool: Pool = serde_json::from_str(&text).map_err(|error| unread(path, &error))?;
    Ok(Kept::Pool(pool))
}

/// Writes `pool` to `path` with its format, as `kept::save` writes a file.
///
/// # Errors
/// The file isn't written.
pub fn save(path: &Path, pool: &Pool) -> io::Result<()> {
    kept::save(path, &Writing { format: FORMAT, pool })
}

/// The format a pool's file says it's in; none written is the first.
#[derive(Deserialize)]
struct Format {
    #[serde(default = "first")]
    format: u32,
}

/// The first format, which wrote none.
fn first() -> u32 {
    1
}

/// A pool as its file holds it, with its format beside its fields.
#[derive(Serialize)]
struct Writing<'a> {
    format: u32,
    #[serde(flatten)]
    pool: &'a Pool,
}

fn unread(path: &Path, error: &serde_json::Error) -> io::Error {
    io::Error::new(ErrorKind::InvalidData, format!("{} doesn't read: {error}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Entry, KeyPair, Signer as _};

    fn folder(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("koyo-pool-file-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        root
    }

    #[test]
    fn a_saved_pool_loads_back_and_no_file_is_no_pool() {
        let root = folder("saved");
        let path = root.join("pool.json");
        assert_eq!(load(&path).unwrap(), Kept::Pool(Pool::default()));
        let key = KeyPair::from_seed(&[7; 32]).unwrap();
        let address = Some("100.64.0.1:6278".parse().unwrap());
        let described = crate::pool::tests::describing("studio", address, crate::System::Linux);
        let pool = Pool::of_one(key.device(), Entry::signed(&key, described, 7));
        save(&path, &pool).unwrap();
        let text = fs::read_to_string(&path).unwrap();
        let loaded = load(&path).unwrap();
        let _ = fs::remove_dir_all(&root);
        assert!(text.contains("\"format\": 2"), "{text}");
        assert_eq!(loaded, Kept::Pool(pool));
    }

    #[test]
    fn a_file_from_before_entries_signed_their_build_is_set_aside_and_no_pool_is_held() {
        let root = folder("earlier");
        let path = root.join("pool.json");
        let earlier = r#"{"added": {"10b6029296d1b082845a9b0bc56708fbf80679b03ccc8de915df8237043ae36b": {"name": "vmi", "address": "100.119.128.59:6278", "system": "Linux", "at": 1797303963313, "signature": "d2b8"}}, "removed": []}"#;
        fs::write(&path, earlier).unwrap();
        let kept = load(&path).unwrap();
        let aside = root.join("pool.earlier.json");
        let moved = fs::read_to_string(&aside).unwrap();
        let gone = !path.exists();
        let again = load(&path).unwrap();
        let _ = fs::remove_dir_all(&root);
        assert_eq!(kept, Kept::Earlier(aside));
        assert_eq!(moved, earlier);
        assert!(gone, "the earlier file is no longer the pool's");
        assert_eq!(again, Kept::Pool(Pool::default()));
    }

    #[test]
    fn a_file_of_this_format_that_doesnt_read_is_an_error_not_set_aside() {
        let root = folder("broken");
        let path = root.join("pool.json");
        fs::write(&path, r#"{"format": 2, "added": 7}"#).unwrap();
        let error = load(&path).unwrap_err();
        let still = path.exists();
        let _ = fs::remove_dir_all(&root);
        assert_eq!(error.kind(), ErrorKind::InvalidData);
        assert!(still);
    }
}
