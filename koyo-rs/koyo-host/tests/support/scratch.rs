//! A folder of a test's own under the checkout's `target/`. A Unix socket's path holds about a
//! hundred bytes and the checkout's takes most of them, so the folder goes by a few digits of a
//! hash.

use std::hash::{DefaultHasher, Hash as _, Hasher as _};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

static NEXT: AtomicU32 = AtomicU32::new(0);

/// A folder of its own for `name`, under the checkout, empty.
pub fn scratch(name: &str) -> PathBuf {
    let mut hasher = DefaultHasher::new();
    (
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed),
        name,
    )
        .hash(&mut hasher);
    let root = Path::new(env!("KOYO_TARGET_DIR"))
        .join("th")
        .join(format!("{:06x}", hasher.finish() & 0xff_ffff));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    std::fs::canonicalize(&root).unwrap()
}
