//! Git filters a test sets in a host's home to hold a move at a step: one that waits on a named
//! pipe until the test writes to it, and one that fails.

use std::path::{Path, PathBuf};
use std::process::Command;

use crate::Host;

/// A named pipe at `path`, which a git filter set to read it waits on until the test writes to
/// it.
fn fifo(path: &Path) {
    let status = Command::new("mkfifo").arg(path).status().unwrap();
    assert!(status.success());
}

/// Has git on `host` run the filter `name` on what `attributes` names in the repository of
/// `project`, as `kind` (`clean` or `smudge`) says: it waits on the pipe `fifo` until the test
/// writes to it, then passes what it's given through. The filter is required, so one that
/// fails stops git.
pub(crate) fn held_filter(
    host: &Host,
    project: &Path,
    (name, kind): (&str, &str),
    attributes: &str,
) -> PathBuf {
    let fifo = host.root.join(format!("{name}.fifo"));
    self::fifo(&fifo);
    let waits = format!("sh -c 'read go < {}; cat'", fifo.display());
    let other = if kind == "clean" { "smudge" } else { "clean" };
    host.configure_git(&[
        (&format!("filter.{name}.{kind}"), &waits),
        (&format!("filter.{name}.{other}"), "cat"),
        (&format!("filter.{name}.required"), "true"),
    ]);
    write_attributes(project, &format!("{attributes} filter={name}\n"));
    fifo
}

/// Has git on `host` fail the filter `name` as `kind` (`clean` or `smudge`) on what
/// `attributes` names in the repository of `project`.
pub(crate) fn failing_filter(
    host: &Host,
    project: &Path,
    (name, kind): (&str, &str),
    attributes: &str,
) {
    let other = if kind == "clean" { "smudge" } else { "clean" };
    host.configure_git(&[
        (&format!("filter.{name}.{kind}"), "false"),
        (&format!("filter.{name}.{other}"), "cat"),
        (&format!("filter.{name}.required"), "true"),
    ]);
    write_attributes(project, &format!("{attributes} filter={name}\n"));
}

/// Gives the repository of `project` the attributes `lines`, its own, which no commit carries.
fn write_attributes(project: &Path, lines: &str) {
    let info = project.join(".git/info");
    std::fs::create_dir_all(&info).unwrap();
    std::fs::write(info.join("attributes"), lines).unwrap();
}

/// Waits until a filter reads the pipe `fifo`, then has it go on.
pub(crate) fn when_read(fifo: &Path) -> std::fs::File {
    std::fs::OpenOptions::new().write(true).open(fifo).unwrap()
}

/// Lets the filter that opened `pipe` go on.
pub(crate) fn go(mut pipe: std::fs::File) {
    use std::io::Write as _;
    pipe.write_all(b"go\n").unwrap();
}
