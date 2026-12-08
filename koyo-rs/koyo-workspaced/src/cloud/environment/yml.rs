//! `.koyo/koyo.yml` (`docs/cloud.md` 3.5): how a project is installed and started, each a shell
//! script run in the checkout by `bash -l`. Only the server reads it.

use serde::Deserialize;

/// The file's whole content: either script may be missing.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct KoyoYml {
    /// Installs the project's dependencies, when a worktree's container is made.
    pub install: Option<String>,
    /// Starts the project's services, each time a worktree's container starts.
    pub start: Option<String>,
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
    fn the_scripts_are_read_and_either_may_be_missing() {
        let yml = b"install: pnpm install --frozen-lockfile\nstart: |\n  pg_ctl start\n  echo up\n";
        assert_eq!(
            parse(yml),
            Ok(KoyoYml {
                install: Some("pnpm install --frozen-lockfile".into()),
                start: Some("pg_ctl start\necho up\n".into()),
            })
        );
        assert_eq!(parse(b"start: make run\n").map(|yml| yml.install), Ok(None));
        assert_eq!(parse(b"\n"), Ok(KoyoYml::default()));
    }

    #[test]
    fn a_key_it_doesn_t_know_or_a_file_that_isn_t_yaml_is_refused() {
        assert!(parse(b"install: x\nbuild: y\n").is_err());
        assert!(parse(b"install: [x\n").is_err());
    }
}
