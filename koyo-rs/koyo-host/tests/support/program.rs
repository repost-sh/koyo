//! A program a test writes to run, written by a process of its own beside its place and moved
//! there whole, as `koyo-termd`'s tests write theirs (`environment::tests::stub_shell`). Written
//! by the test's own process, it would be open for writing in whatever another test's thread
//! starts meanwhile, until that program runs, and Linux runs no file open for writing anywhere
//! ("Text file busy").

use std::path::Path;
use std::process::Command;

/// Writes `text`, a program with its `#!` line, at `path`, executable.
pub fn write(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let writes = r#"printf '%s' "$1" > "$2.$$" && chmod 755 "$2.$$" && mv "$2.$$" "$2""#;
    let written = Command::new("/bin/sh")
        .args(["-c", writes, "sh", text])
        .arg(path)
        .status()
        .unwrap();
    assert!(written.success(), "{} wasn't written", path.display());
}
