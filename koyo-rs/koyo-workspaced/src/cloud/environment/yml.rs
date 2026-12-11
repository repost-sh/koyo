//! `.koyo/koyo.yml` (`docs/cloud.md` 3.5): the compose files whose services a worktree runs, how
//! the project is installed and started, each a shell script run in the checkout by `bash -l`,
//! and the long-running processes Koyo runs in it, each in a terminal of its own. Every key may
//! be missing, and a project that needs nothing has none. Only the server reads it.

use std::collections::BTreeMap;

use koyo_term_control::terminal::is_terminal_name;
use serde::Deserialize;

/// The file's whole content.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct KoyoYml {
    /// The compose files whose services run each time a worktree's container starts, before
    /// `start`, each a path in the checkout.
    #[serde(default)]
    pub services: Vec<String>,
    /// Installs the project's dependencies, when a worktree's container is made.
    pub install: Option<String>,
    /// Starts what else the project runs, each time a worktree's container starts.
    pub start: Option<String>,
    /// The project's long-running processes, a web server, a worker, a watcher, each run by
    /// Koyo in a terminal of its own, named after it, each time a worktree's container starts,
    /// after `start`: its command, a line run in the checkout by the container's login shell.
    #[serde(default)]
    pub processes: BTreeMap<ProcessName, String>,
}

/// A process's name, which its terminal is called by: a name the terminal daemon takes.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
#[serde(try_from = "String")]
pub struct ProcessName(String);

impl ProcessName {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for ProcessName {
    type Error = String;

    fn try_from(name: String) -> Result<Self, Self::Error> {
        if is_terminal_name(&name) {
            Ok(ProcessName(name))
        } else {
            Err(format!(
                "{name:?} isn't a terminal name: lowercase letters, digits and dashes, up to 32, \
                 starting with a letter or digit"
            ))
        }
    }
}

/// The file `bytes` hold; what's wrong with it, in the parser's words, when it isn't one.
pub fn parse(bytes: &[u8]) -> Result<KoyoYml, String> {
    if bytes.iter().all(u8::is_ascii_whitespace) {
        return Ok(KoyoYml::default());
    }
    serde_saphyr::from_slice(bytes).map_err(|error| format!(".koyo/koyo.yml doesn't read: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_services_and_scripts_are_read_and_any_may_be_missing() {
        let services = "services:\n  - compose.yml\n  - .koyo/compose.yml\n";
        let scripts = "install: pnpm install\nstart: |\n  pnpm dev &\n  echo up\n";
        let yml = format!("{services}{scripts}");
        assert_eq!(
            parse(yml.as_bytes()),
            Ok(KoyoYml {
                services: vec!["compose.yml".into(), ".koyo/compose.yml".into()],
                install: Some("pnpm install".into()),
                start: Some("pnpm dev &\necho up\n".into()),
                processes: BTreeMap::new(),
            })
        );
        assert_eq!(parse(b"start: make run\n").map(|yml| yml.services), Ok(Vec::new()));
        assert_eq!(parse(b"services: [compose.yml]\n").map(|yml| yml.install), Ok(None));
        assert_eq!(parse(b"\n"), Ok(KoyoYml::default()));
    }

    #[test]
    fn the_processes_are_read_by_their_names_each_a_terminal_s() {
        let yml = parse(b"processes:\n  web: pnpm dev\n  worker: pnpm worker\n").unwrap();
        let processes: Vec<(&str, &str)> = (yml.processes.iter())
            .map(|(name, command)| (name.as_str(), command.as_str()))
            .collect();
        assert_eq!(processes, [("web", "pnpm dev"), ("worker", "pnpm worker")]);
        assert_eq!(parse(b"start: make run\n").map(|yml| yml.processes.len()), Ok(0));
        let refused = parse(b"processes:\n  Web Server: pnpm dev\n").unwrap_err();
        assert!(refused.contains("\"Web Server\" isn't a terminal name"), "{refused}");
    }

    #[test]
    fn a_key_it_doesn_t_know_or_a_file_that_isn_t_yaml_is_refused() {
        assert!(parse(b"install: x\nbuild: y\n").is_err());
        assert!(parse(b"install: [x\n").is_err());
    }
}
