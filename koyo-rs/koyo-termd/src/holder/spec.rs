//! What a holder runs (`DESIGN` 4.1): the program, its whole environment and its folder, as the
//! terminal daemon reads them from the terminal's record and its host (`session::pty::command`),
//! handed to the holder it starts as a line of JSON on its standard input, so both build one
//! command from one description. Each word stays the operating system's string, whatever it holds.

use std::ffi::OsString;

use koyo_term_control::{Handle, Size};
use portable_pty::CommandBuilder;
use serde::{Deserialize, Serialize};

/// A terminal's program, as its holder starts it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Spec {
    /// The program and its arguments; `None` for the user's login shell, as the PTY starts it.
    pub program: Option<Vec<OsString>>,
    /// Its whole environment, in order: a variable named twice is the last one's.
    pub env: Vec<(OsString, OsString)>,
    pub cwd: OsString,
}

impl Spec {
    /// The command the PTY starts it with.
    pub fn builder(&self) -> CommandBuilder {
        let mut builder = match &self.program {
            None => CommandBuilder::new_default_prog(),
            Some(argv) => CommandBuilder::from_argv(argv.clone()),
        };
        builder.env_clear();
        for (key, value) in &self.env {
            builder.env(key, value);
        }
        builder.cwd(&self.cwd);
        builder
    }
}

/// What a holder is started with: whose terminal it holds, its program, the terminal's size, and
/// the file of the program's environment a container's helper takes (`container_exec::Given`),
/// which the holder removes once the program ended, as the helper may not have taken it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Start {
    pub handle: Handle,
    pub spec: Spec,
    pub size: Size,
    pub given: Option<OsString>,
}

#[cfg(test)]
mod tests {
    use std::os::unix::ffi::OsStringExt as _;

    use super::*;

    #[test]
    fn a_spec_keeps_every_word_whatever_it_holds_and_builds_its_command() {
        let odd = OsString::from_vec(vec![b'a', 0xff, b'z']);
        let spec = Spec {
            program: Some(vec!["/bin/echo".into(), odd.clone()]),
            env: vec![("A".into(), "1".into()), ("A".into(), "2".into()), ("B".into(), odd.clone())],
            cwd: "/tmp".into(),
        };
        let read: Spec = serde_json::from_str(&serde_json::to_string(&spec).unwrap()).unwrap();
        assert_eq!(read, spec);
        let builder = read.builder();
        assert_eq!(builder.get_argv(), &vec![OsString::from("/bin/echo"), odd.clone()]);
        assert_eq!(builder.get_env("A"), Some("2".as_ref()));
        assert_eq!(builder.get_env("B"), Some(odd.as_os_str()));
        assert_eq!(builder.get_env("PATH"), None);
        assert!(Spec { program: None, ..spec }.builder().is_default_prog());
    }
}
