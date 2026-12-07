//! The user's own shell, as a daemon finds it: what `$SHELL` says, else what the system's user
//! database names, since a daemon a service manager starts has no `$SHELL` (`docs/remote.md`
//! 7.3); and the user's name, as the database has it.

use std::ffi::{CStr, OsStr, OsString};
use std::os::unix::ffi::OsStrExt as _;
use std::path::PathBuf;

/// The user's shell: `shell`, the value of `$SHELL`, unless it's unset or empty, else the one
/// the user database names for this user. `None` when neither names one.
pub fn user_shell(shell: Option<OsString>) -> Option<PathBuf> {
    match shell.filter(|shell| !shell.is_empty()) {
        Some(shell) => Some(PathBuf::from(shell)),
        None => database_shell(),
    }
}

/// The login shell the user database names for this user; `/bin/sh` when its field is
/// empty, which is what an empty one means (passwd(5)). `None` with no entry for this user.
fn database_shell() -> Option<PathBuf> {
    this_users_entry(|entry| {
        if entry.pw_shell.is_null() {
            return PathBuf::from("/bin/sh");
        }
        // SAFETY: a found entry's `pw_shell` is a NUL-terminated string in the buffer the
        // entry was read into, which is still alive.
        let shell = unsafe { CStr::from_ptr(entry.pw_shell) };
        if shell.is_empty() {
            PathBuf::from("/bin/sh")
        } else {
            PathBuf::from(OsStr::from_bytes(shell.to_bytes()))
        }
    })
}

/// This user's name, as the user database has it, which `id -un` says. `None` with no entry for
/// this user, or one with no name.
pub fn user_name() -> Option<String> {
    this_users_entry(|entry| {
        if entry.pw_name.is_null() {
            return None;
        }
        // SAFETY: a found entry's `pw_name` is a NUL-terminated string in the buffer the entry
        // was read into, which is still alive.
        let name = unsafe { CStr::from_ptr(entry.pw_name) };
        Some(name.to_string_lossy().into_owned())
    })
    .flatten()
}

/// What `read` takes of this user's entry in the user database, while the strings it points at
/// are alive. `None` with no entry for this user.
fn this_users_entry<T>(read: impl FnOnce(&libc::passwd) -> T) -> Option<T> {
    let mut size = 1024;
    loop {
        let mut buffer: Vec<libc::c_char> = vec![0; size];
        // SAFETY: a `passwd` is plain pointers and integers, for which zero is a valid value.
        let mut entry = unsafe { std::mem::zeroed::<libc::passwd>() };
        let mut found: *mut libc::passwd = std::ptr::null_mut();
        // SAFETY: `getpwuid_r` writes the entry into `entry`, the strings it points at into
        // `buffer`, at most its length, and whether it found one into `found`, all locals that
        // outlive the call; `getuid` takes nothing and can't fail.
        let result = unsafe {
            libc::getpwuid_r(
                libc::getuid(),
                &raw mut entry,
                buffer.as_mut_ptr(),
                buffer.len(),
                &raw mut found,
            )
        };
        if result == libc::ERANGE && size < 1 << 20 {
            size *= 4;
            continue;
        }
        if result != 0 || found.is_null() {
            return None;
        }
        return Some(read(&entry));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_unset_shell_is_the_one_the_user_database_names() {
        let named = user_shell(None).unwrap();
        assert!(named.is_absolute(), "{}", named.display());
        assert_eq!(user_shell(Some(OsString::new())), Some(named));
        assert_eq!(
            user_shell(Some("/opt/bin/fish".into())),
            Some(PathBuf::from("/opt/bin/fish"))
        );
    }
}
