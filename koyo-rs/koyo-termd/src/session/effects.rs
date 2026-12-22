//! What the engine reports as it parses the program's output, acted on by the session: query
//! replies back to the program, the title and working directory into the record, bells and
//! notifications into its status.

use koyo_term_control::{EventKind, titled};
use koyo_term_engine::Effect;

use super::Session;

impl Session {
    pub(super) fn effects(&mut self) {
        for effect in self.engine.take_effects() {
            match effect {
                Effect::WriteBack(bytes) => self.write_pty(&bytes),
                Effect::Title(said) => {
                    self.record.title = titled(said);
                    let title = self.record.title.clone();
                    self.tell(&EventKind::Title { title }, false);
                }
                Effect::Pwd(uri) => {
                    if let Some(path) = file_uri_path(&uri) {
                        self.record.cwd.clone_from(&path);
                        let outside_worktree = self.record.outside_worktree();
                        self.tell(
                            &EventKind::Cwd {
                                cwd: path,
                                outside_worktree,
                            },
                            false,
                        );
                    }
                }
                Effect::Bell => self.status.bell(std::time::Instant::now()),
                Effect::Notification { title, body } => self.status.notification(&title, &body),
                Effect::Progress(progress) => {
                    self.record.progress = match progress {
                        koyo_term_engine::Progress::Remove => None,
                        koyo_term_engine::Progress::Set(pct) => {
                            Some(koyo_term_control::Progress::Percent(pct))
                        }
                        koyo_term_engine::Progress::Error(pct) => {
                            Some(koyo_term_control::Progress::Error(pct))
                        }
                        koyo_term_engine::Progress::Indeterminate => {
                            Some(koyo_term_control::Progress::Indeterminate)
                        }
                        koyo_term_engine::Progress::Paused(pct) => {
                            Some(koyo_term_control::Progress::Paused(pct))
                        }
                    };
                    self.publish(false);
                }
                Effect::Clipboard(_) | Effect::RenderHold(_) => {}
            }
        }
    }
}

/// `file://host/path` to the path, percent-decoded; or zsh's `kitty-shell-cwd://host/path`,
/// which Ghostty's integration sends as it is.
fn file_uri_path(uri: &str) -> Option<std::path::PathBuf> {
    if let Some(rest) = uri.strip_prefix("kitty-shell-cwd://") {
        return Some(rest[rest.find('/')?..].into());
    }
    let rest = uri.strip_prefix("file://")?;
    let path = &rest[rest.find('/')?..];
    let mut bytes = Vec::with_capacity(path.len());
    let mut chars = path.bytes();
    while let Some(byte) = chars.next() {
        if byte == b'%' {
            let hex: Vec<u8> = chars.by_ref().take(2).collect();
            if let Ok(text) = std::str::from_utf8(&hex)
                && let Ok(value) = u8::from_str_radix(text, 16)
            {
                bytes.push(value);
                continue;
            }
            bytes.push(b'%');
            bytes.extend(hex);
        } else {
            bytes.push(byte);
        }
    }
    Some(std::path::PathBuf::from(
        String::from_utf8_lossy(&bytes).into_owned(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_uris_become_paths() {
        assert_eq!(
            file_uri_path("file://mac.local/Users/x/a%20b"),
            Some("/Users/x/a b".into())
        );
        assert_eq!(file_uri_path("file:///tmp"), Some("/tmp".into()));
        assert_eq!(
            file_uri_path("kitty-shell-cwd://mac.local/Users/x/a b"),
            Some("/Users/x/a b".into())
        );
        assert_eq!(file_uri_path("https://x"), None);
    }
}
