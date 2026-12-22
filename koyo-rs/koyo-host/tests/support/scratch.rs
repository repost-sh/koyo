//! A folder of a test's own under the checkout's `target/th`, in its process's folder, which goes
//! by the process's id. A Unix socket's path holds about a hundred bytes and the checkout's takes
//! most of them, so a test's folder goes by a few digits of a hash. A test ends what it started
//! and removes its folder as it ends; one killed first can't, so a process, as it makes its first,
//! takes away the folders of the processes that no longer run: the terminals still held in them
//! closed as no daemon will take them back (`holder::manager::close`), then the folders removed.

use std::hash::{DefaultHasher, Hash as _, Hasher as _};
use std::io;
use std::os::unix::fs::FileTypeExt as _;
use std::path::{Path, PathBuf};
use std::sync::Once;
use std::sync::atomic::{AtomicU32, Ordering};

use koyo_termd::holder::manager;

static NEXT: AtomicU32 = AtomicU32::new(0);
static SWEPT: Once = Once::new();

/// A folder of its own for `name`, under the checkout, empty.
pub fn scratch(name: &str) -> PathBuf {
    let tests = Path::new(env!("KOYO_TARGET_DIR")).join("th");
    let ours = tests.join(std::process::id().to_string());
    SWEPT.call_once(|| {
        sweep(&tests);
        let _ = std::fs::remove_dir_all(&ours);
    });
    let mut hasher = DefaultHasher::new();
    (NEXT.fetch_add(1, Ordering::Relaxed), name).hash(&mut hasher);
    let root = ours.join(format!("{:06x}", hasher.finish() & 0xff_ffff));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    std::fs::canonicalize(&root).unwrap()
}

/// Takes away each folder in `tests` whose process no longer runs: the terminals their holders
/// still keep closed, all at once, then the folders removed.
fn sweep(tests: &Path) {
    let Ok(folders) = std::fs::read_dir(tests) else {
        return;
    };
    let left: Vec<PathBuf> = (folders.flatten())
        .filter(|folder| {
            let pid = (folder.file_name().to_str())
                .and_then(|name| name.parse::<u32>().ok())
                .and_then(|pid| libc::pid_t::try_from(pid).ok());
            !pid.is_some_and(runs)
        })
        .map(|folder| folder.path())
        .collect();
    let mut sockets = Vec::new();
    for folder in &left {
        holders(folder, &mut sockets);
    }
    std::thread::scope(|scope| {
        for socket in &sockets {
            scope.spawn(|| manager::close(socket));
        }
    });
    for folder in left {
        let _ = std::fs::remove_dir_all(folder);
    }
}

/// Whether the process `pid` runs: whether the system would let it be sent a signal, or refuses
/// it only for being another user's.
fn runs(pid: libc::pid_t) -> bool {
    // SAFETY: `kill` with no signal sends none; it takes two integers and touches no memory.
    let asked = unsafe { libc::kill(pid, 0) };
    asked == 0 || io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
}

/// Adds to `found` the sockets of terminals' holders in `folder` and the folders in it.
fn holders(folder: &Path, found: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return;
    };
    for entry in entries.flatten() {
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        let path = entry.path();
        if kind.is_dir() {
            holders(&path, found);
        } else if kind.is_socket() && manager::is_socket(&path) {
            found.push(path);
        }
    }
}
