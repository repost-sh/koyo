//! A container's files, read, written as `koyo` with their mode, and removed, through Incus.

use std::fs;
use std::os::unix::fs::PermissionsExt as _;
use std::path::Path;

use super::web;

#[test]
fn a_file_is_written_as_koyo_with_its_mode_read_back_and_removed() {
    let web = web("place-files");
    let path = format!("{}/.config-notes", web.layout.home);
    assert_eq!(web.container.read(&path).unwrap(), None);

    web.container.write(&path, b"\x00one\nTWO=2\xff", 0o600).unwrap();
    assert_eq!(web.container.read(&path).unwrap().as_deref(), Some(&b"\x00one\nTWO=2\xff"[..]));
    assert_eq!(fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
    let push = (web.standin.changes().into_iter())
        .find(|request| request.method == "POST" && request.header("X-Incus-type") == Some("file"))
        .unwrap();
    assert_eq!(push.header("X-Incus-uid"), Some("1000"));
    assert_eq!(push.header("X-Incus-gid"), Some("1000"));
    assert_eq!(push.header("X-Incus-mode"), Some("0600"));

    web.container.remove(&path).unwrap();
    assert_eq!(web.container.read(&path).unwrap(), None);
    assert!(!Path::new(&path).exists());
    assert!(web.container.remove(&path).unwrap_err().is_not_found());
}
