//! Stamps the build with the commit the checkout is at, `git rev-parse HEAD`, as `KOYO_COMMIT`: a
//! build is its release and that commit, which its device says in its entry of the pool, so two
//! builds of one release are told apart. It runs again whenever the checkout's HEAD, or the
//! branch HEAD is on, moves. A build that isn't made in a git checkout fails here, saying so.

use std::path::{Path, PathBuf};
use std::process::Command;

fn main() -> Result<(), String> {
    let checkout = Path::new(env!("CARGO_MANIFEST_DIR"));
    let commit = git(checkout, &["rev-parse", "HEAD"])?;
    println!("cargo:rustc-env=KOYO_COMMIT={commit}");
    let mut moved = vec![
        git_path(checkout, "HEAD")?,
        git_path(checkout, "packed-refs")?,
    ];
    if let Ok(branch) = git(checkout, &["symbolic-ref", "-q", "HEAD"]) {
        moved.push(git_path(checkout, &branch)?);
    }
    for path in moved.iter().filter(|path| path.exists()) {
        println!("cargo:rerun-if-changed={}", path.display());
    }
    Ok(())
}

/// Where git keeps `name` of the checkout `at`, absolute.
fn git_path(at: &Path, name: &str) -> Result<PathBuf, String> {
    git(
        at,
        &["rev-parse", "--path-format=absolute", "--git-path", name],
    )
    .map(PathBuf::from)
}

/// What git, run in `at` with `args`, printed, its last line's end left off.
fn git(at: &Path, args: &[&str]) -> Result<String, String> {
    let ran = Command::new("git")
        .current_dir(at)
        .args(args)
        .output()
        .map_err(|error| {
            format!("a build is stamped with its commit, and git didn't run: {error}")
        })?;
    if !ran.status.success() {
        return Err(format!(
            "a build is stamped with its commit, and `git {}` failed: {}",
            args.join(" "),
            String::from_utf8_lossy(&ran.stderr).trim()
        ));
    }
    String::from_utf8(ran.stdout)
        .map(|out| out.trim_end().to_owned())
        .map_err(|error| format!("git said what isn't UTF-8: {error}"))
}
