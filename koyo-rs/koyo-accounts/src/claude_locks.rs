//! Port of claude-swap's `claude_locks.py` (0fe22a8): Claude Code's own advisory lock on its
//! global config, taken while Koyo changes a key of it (`claude_config`).
//!
//! Claude Code guards its `~/.claude.json` writes with npm's `proper-lockfile` (verified against
//! 2.1.218):
//!
//! - The lock is a **directory**; `mkdir`'s atomicity is the mutex.
//! - The config lock (`~/.claude.json.lock`) is stale after 10 s, and a live holder touches it
//!   every 5 s.
//!
//! A stale lock is taken over under a sibling `.takeover` directory, re-checked inside it, so
//! two waiters that saw the same dead holder can't both remove it (#420). Claude Code never
//! looks at that directory.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime};

use crate::random::random_u64;
use crate::{AccountsError, Env, Result, fsutil, paths};

/// The config lock keeps proper-lockfile's defaults: stale after 10 s.
pub const CONFIG_STALENESS: Duration = Duration::from_secs(10);
/// A little faster than Claude Code's 5 s, for margin.
pub const TOUCH_INTERVAL: Duration = Duration::from_secs(3);
/// How long the lock is waited for: Claude Code holds it for a local read-modify-write.
pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(9);
/// A short back-off after an arm declines, so the retry loop can't spin hot.
const DECLINE_BACKOFF: Duration = Duration::from_millis(50);
pub const TAKEOVER_SUFFIX: &str = ".takeover";
/// The takeover directory is held for one stat and rmdir; older, its holder died mid-takeover.
pub const TAKEOVER_STALENESS: Duration = Duration::from_secs(5);

/// The global config's write lock, `~/.claude.json.lock`.
pub fn config_lock_dir(env: &Env) -> PathBuf {
    sibling_lock(&paths::global_config_path(env))
}

/// `path` with `.lock` added to its name, beside it.
pub(crate) fn sibling_lock(path: &Path) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_owned();
    name.push(".lock");
    path.with_file_name(name)
}

/// How long ago `path` was last modified, as `time.time() - st_mtime`; `None` when it's gone.
fn age(path: &Path, follow: bool) -> Option<Duration> {
    let meta = if follow {
        path.metadata()
    } else {
        path.symlink_metadata()
    };
    let modified = meta.ok()?.modified().ok()?;
    Some(
        SystemTime::now()
            .duration_since(modified)
            .unwrap_or(Duration::ZERO),
    )
}

/// Removes `lock` if it's still stale, under the takeover directory; whether this call did.
fn remove_if_still_stale(env: &Env, lock: &Path, staleness: Duration) -> bool {
    let mut name = lock.file_name().unwrap_or_default().to_owned();
    name.push(TAKEOVER_SUFFIX);
    let takeover = lock.with_file_name(name);
    match fsutil::mkdir(env, &takeover) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
            if age(&takeover, false).is_some_and(|age| age > TAKEOVER_STALENESS)
                && fsutil::rmdir(env, &takeover).is_err()
            {
                fsutil::remove_file(env, &takeover).ok();
            }
            return false;
        }
        Err(_) => return false,
    }
    let removed =
        age(lock, true).is_some_and(|age| age > staleness) && fsutil::rmdir(env, lock).is_ok();
    fsutil::rmdir(env, &takeover).ok();
    removed
}

/// A held proper-lockfile lock, touched while it's held and removed when it's dropped.
pub struct LockDir {
    dir: PathBuf,
    env: Env,
    stop: Option<mpsc::Sender<()>>,
    toucher: Option<JoinHandle<()>>,
}

/// Takes the directory lock `dir` within `timeout` (default [`DEFAULT_TIMEOUT`]), taking over
/// one older than `staleness`, and keeps it fresh while it's held.
///
/// # Errors
/// [`AccountsError::ClaudeCodeLockTimeout`] when it stayed held; the guard's refusal.
pub fn proper_lockfile(
    env: &Env,
    dir: &Path,
    timeout: Option<Duration>,
    staleness: Duration,
) -> Result<LockDir> {
    let timeout = timeout.unwrap_or(DEFAULT_TIMEOUT);
    if let Some(parent) = dir.parent() {
        fsutil::create_dir_all(env, parent)?;
    }
    let start = Instant::now();
    loop {
        match fsutil::mkdir(env, dir) {
            Ok(()) => break,
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(error) => {
                return Err(AccountsError::io(
                    format!("taking {}", dir.display()),
                    error,
                ));
            }
        }
        if start.elapsed() > timeout {
            return Err(AccountsError::ClaudeCodeLockTimeout(format!(
                "Could not acquire {} — Claude Code appears to be refreshing credentials. \
                 Retry in a few seconds.",
                dir.file_name().unwrap_or_default().to_string_lossy()
            )));
        }
        let Some(held) = age(dir, true) else {
            fsutil::nap_within(DECLINE_BACKOFF, start, timeout);
            continue;
        };
        if held > staleness {
            if !remove_if_still_stale(env, dir, staleness) {
                fsutil::nap_within(DECLINE_BACKOFF, start, timeout);
            }
            continue;
        }
        fsutil::nap_within(jitter(), start, timeout);
    }
    let (stop, stopped) = mpsc::channel::<()>();
    let toucher = {
        let (env, dir) = (env.clone(), dir.to_owned());
        std::thread::spawn(move || touch_while_held(&env, &dir, &stopped, staleness))
    };
    Ok(LockDir {
        dir: dir.to_owned(),
        env: env.clone(),
        stop: Some(stop),
        toucher: Some(toucher),
    })
}

/// 0.25–0.5 s, as cswap's `0.25 + random() * 0.25`.
fn jitter() -> Duration {
    Duration::from_millis(250 + random_u64() % 250)
}

fn touch_while_held(env: &Env, dir: &Path, stopped: &mpsc::Receiver<()>, staleness: Duration) {
    let mut warned = false;
    let mut last_ok = Instant::now();
    loop {
        match stopped.recv_timeout(TOUCH_INTERVAL) {
            Err(RecvTimeoutError::Timeout) => {}
            Ok(()) | Err(RecvTimeoutError::Disconnected) => return,
        }
        match fsutil::touch(env, dir) {
            Ok(()) => (last_ok, warned) = (Instant::now(), false),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return,
            Err(error) => {
                if !warned && last_ok.elapsed() > staleness {
                    warned = true;
                    log::warn!(
                        "Could not refresh {} ({error}); its mtime stops advancing, so a \
                         waiter may take it over as stale",
                        dir.display()
                    );
                }
            }
        }
    }
}

impl Drop for LockDir {
    fn drop(&mut self) {
        drop(self.stop.take());
        if let Some(toucher) = self.toucher.take() {
            toucher.join().ok();
        }
        match fsutil::rmdir(&self.env, &self.dir) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => log::warn!(
                "Lock {} vanished while held (taken over as stale?)",
                self.dir.display()
            ),
            Err(error) => log::warn!("Failed to release lock {}: {error}", self.dir.display()),
        }
    }
}

/// Claude Code's global-config write lock, `~/.claude.json.lock`.
///
/// # Errors
/// As [`proper_lockfile`].
pub fn claude_config_lock(env: &Env, timeout: Option<Duration>) -> Result<LockDir> {
    proper_lockfile(env, &config_lock_dir(env), timeout, CONFIG_STALENESS)
}

#[cfg(test)]
mod tests;
