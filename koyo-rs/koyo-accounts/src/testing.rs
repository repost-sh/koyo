//! What tests run on instead of the machine: a sandbox folder in the build's target folder with a
//! home in it. A sandbox's [`Env`] has the guard on: nothing it runs writes outside its folder or
//! under the person's real login.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use crate::Env;
use crate::env::Vars;

/// A folder of a test's own under the build's target folder, removed when it's dropped.
pub struct Sandbox {
    root: PathBuf,
    pub vars: Vars,
}

impl Sandbox {
    pub fn new() -> Sandbox {
        static COUNT: AtomicU64 = AtomicU64::new(0);
        let root = Path::new(env!("KOYO_TARGET_DIR")).join(format!(
            "accounts-tests/{}-{}",
            std::process::id(),
            COUNT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::remove_dir_all(&root).ok();
        std::fs::create_dir_all(root.join("home")).ok();
        let root = root.canonicalize().unwrap_or(root);
        Sandbox {
            root,
            vars: Vars::default(),
        }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// The sandbox's home, the tests' `Path.home()`.
    pub fn home(&self) -> PathBuf {
        self.root.join("home")
    }

    /// An `Env` on this sandbox, as it is now: change `vars` before taking one.
    pub fn env(&self) -> Env {
        Env {
            home: self.home(),
            vars: self.vars.clone(),
            sandbox: Some(self.root.clone()),
        }
    }
}

impl Default for Sandbox {
    fn default() -> Self {
        Sandbox::new()
    }
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.root).ok();
    }
}

/// An epoch as an ISO stamp in UTC, as cswap's tests write them: `Z`, and microseconds when
/// there are any (Python's `isoformat()`).
#[cfg(test)]
pub(crate) fn iso(epoch: f64) -> String {
    let at = crate::oauth::utc_at(epoch).unwrap();
    let precision = if at.timestamp_subsec_micros() == 0 {
        chrono::SecondsFormat::Secs
    } else {
        chrono::SecondsFormat::Micros
    };
    at.to_rfc3339_opts(precision, true)
}
