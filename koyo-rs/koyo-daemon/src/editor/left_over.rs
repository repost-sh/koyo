//! A server that a program which died left running: its folder names it, and it holds the
//! port or the socket the next server needs.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// How often the end of a server ended is looked for.
const LOOK: Duration = Duration::from_millis(10);

/// Ends the server the file `named` names, with what it started, when it runs `node`, and waits
/// up to `within` for it to be gone. The file goes either way.
pub fn end_left_over(named: &Path, node: &Path, within: Duration) {
    let pid = fs::read_to_string(named)
        .ok()
        .and_then(|pid| pid.trim().parse::<i32>().ok());
    let _ = fs::remove_file(named);
    let Some(pid) = pid.filter(|pid| runs(*pid, node)) else {
        return;
    };
    log::info!("ending the Editor's server a program before this one left (process {pid})");
    // SAFETY: a signal to the process group the server was started as the leader of.
    unsafe {
        libc::killpg(pid, libc::SIGKILL);
    }
    let asked = Instant::now();
    while alive(pid) && asked.elapsed() < within {
        std::thread::park_timeout(LOOK);
    }
}

/// Whether the process `pid` runs `executable`, each as the file system resolves it.
fn runs(pid: i32, executable: &Path) -> bool {
    let theirs = program(pid).and_then(|theirs| theirs.canonicalize().ok());
    theirs.is_some() && theirs == executable.canonicalize().ok()
}

/// Whether the process `pid` is still there to signal.
fn alive(pid: i32) -> bool {
    // SAFETY: a null signal, which only asks whether the process is there.
    unsafe { libc::kill(pid, 0) == 0 }
}

/// The program the process `pid` runs, as the kernel has it.
#[cfg(target_os = "linux")]
fn program(pid: i32) -> Option<PathBuf> {
    fs::read_link(format!("/proc/{pid}/exe")).ok()
}

/// The program the process `pid` runs, as the kernel has it.
#[cfg(target_os = "macos")]
fn program(pid: i32) -> Option<PathBuf> {
    let mut path = [0u8; 4096];
    // SAFETY: a buffer of the size the call is told, filled with the path's bytes.
    let length = unsafe { libc::proc_pidpath(pid, path.as_mut_ptr().cast(), 4096) };
    let length = usize::try_from(length).ok().filter(|length| *length > 0)?;
    Some(PathBuf::from(
        String::from_utf8_lossy(&path[..length]).into_owned(),
    ))
}

#[cfg(test)]
mod tests {
    use std::process::Command;

    use super::*;

    #[test]
    fn a_running_child_is_known_by_its_program_and_another_program_is_not() {
        let mut child = Command::new("/bin/sleep").arg("30").spawn().expect("a child");
        let pid = i32::try_from(child.id()).expect("a pid");
        assert!(runs(pid, Path::new("/bin/sleep")));
        assert!(!runs(pid, Path::new("/bin/cat")));
        let _ = child.kill();
        let _ = child.wait();
    }
}
