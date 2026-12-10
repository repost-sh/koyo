//! Port of claude-swap's `paths.py` (0fe22a8): Koyo reads and writes the files Claude Code
//! does, found as Claude Code finds them.
//!
//! - Config home: `CLAUDE_CONFIG_DIR` if set, else `~/.claude`.
//! - Global config: `<config home>/.config.json` if it's a regular file that is non-empty, or
//!   empty and writable with no `.claude.json` (Claude Code 2.1.299's rule); otherwise
//!   `(CLAUDE_CONFIG_DIR || $HOME)/.claude.json`. `.claude.json` sits in the home, not in
//!   `.claude/`.

use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};

use crate::{Env, Vars};

/// The config home: `CLAUDE_CONFIG_DIR`, else `~/.claude`.
pub fn claude_config_home(env: &Env) -> PathBuf {
    config_home_in(&env.home, &env.vars)
}

/// The config home of `home` under `vars`: `CLAUDE_CONFIG_DIR`, else `<home>/.claude`.
fn config_home_in(home: &Path, vars: &Vars) -> PathBuf {
    match vars.config_dir() {
        Some(dir) => PathBuf::from(dir),
        None => home.join(".claude"),
    }
}

/// Claude Code 2.1.299's choice between `.config.json` and `.claude.json`.
fn pick_global_config(legacy: &Path, global: PathBuf) -> PathBuf {
    let Ok(meta) = legacy.metadata() else {
        return global;
    };
    let writable = meta.permissions().mode() & 0o222 != 0;
    if meta.is_file() && (meta.len() > 0 || (writable && !global.exists())) {
        legacy.to_owned()
    } else {
        global
    }
}

/// The global config: the legacy `<config home>/.config.json` when Claude Code would use it,
/// else `(CLAUDE_CONFIG_DIR || $HOME)/.claude.json`.
pub fn global_config_path(env: &Env) -> PathBuf {
    global_config_in(&env.home, &env.vars)
}

/// The global config of `home` under `vars`, as [`global_config_path`] finds it.
fn global_config_in(home: &Path, vars: &Vars) -> PathBuf {
    let [legacy, global] = global_config_sought_in(home, vars);
    pick_global_config(&legacy, global)
}

/// Where the global config of `home` under `vars` may be, as [`global_config_in`] picks it: the
/// legacy `.config.json` in the config home, and `.claude.json`; for what watches the file
/// Claude Code reads now and the one it would read instead.
pub fn global_config_sought_in(home: &Path, vars: &Vars) -> [PathBuf; 2] {
    let base = vars
        .config_dir()
        .map_or_else(|| home.to_owned(), PathBuf::from);
    [
        config_home_in(home, vars).join(".config.json"),
        base.join(".claude.json"),
    ]
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;
    use crate::testing::Sandbox;

    #[test]
    fn default_is_dot_claude_in_home() {
        let sandbox = Sandbox::new();
        assert_eq!(
            claude_config_home(&sandbox.env()),
            sandbox.home().join(".claude")
        );
    }

    #[test]
    fn respects_env_var() {
        let mut sandbox = Sandbox::new();
        let custom = sandbox.root().join("custom-claude");
        sandbox.vars.claude_config_dir = Some(custom.to_str().unwrap().to_owned());
        assert_eq!(claude_config_home(&sandbox.env()), custom);
        sandbox.vars.claude_config_dir = Some(String::new());
        assert_eq!(
            claude_config_home(&sandbox.env()),
            sandbox.home().join(".claude")
        );
    }

    #[test]
    fn default_returns_homedir_claude_json() {
        let sandbox = Sandbox::new();
        assert_eq!(
            global_config_path(&sandbox.env()),
            sandbox.home().join(".claude.json")
        );
    }

    #[test]
    fn ccd_set_returns_ccd_claude_json() {
        let mut sandbox = Sandbox::new();
        let custom = sandbox.root().join("ccd");
        fs::create_dir_all(&custom).unwrap();
        sandbox.vars.claude_config_dir = Some(custom.to_str().unwrap().to_owned());
        assert_eq!(
            global_config_path(&sandbox.env()),
            custom.join(".claude.json")
        );
    }

    #[test]
    fn legacy_config_json_takes_precedence() {
        let sandbox = Sandbox::new();
        let legacy = sandbox.home().join(".claude/.config.json");
        fs::create_dir_all(legacy.parent().unwrap()).unwrap();
        fs::write(&legacy, "{}").unwrap();
        assert_eq!(global_config_path(&sandbox.env()), legacy);
    }

    #[test]
    fn legacy_config_json_in_ccd_takes_precedence() {
        let mut sandbox = Sandbox::new();
        let custom = sandbox.root().join("ccd");
        fs::create_dir_all(&custom).unwrap();
        sandbox.vars.claude_config_dir = Some(custom.to_str().unwrap().to_owned());
        let legacy = custom.join(".config.json");
        fs::write(&legacy, "{}").unwrap();
        assert_eq!(global_config_path(&sandbox.env()), legacy);
    }

    #[test]
    fn legacy_config_rule_matches_claude_code_2_1_299() {
        let cases = [
            ("absent", false, false),
            ("empty", true, false),
            ("empty", false, true),
            ("empty_readonly", false, false),
            ("nonempty", true, true),
            ("directory", false, false),
        ];
        for (kind, global_present, expect_legacy) in cases {
            let sandbox = Sandbox::new();
            let legacy = sandbox.home().join(".claude/.config.json");
            fs::create_dir_all(legacy.parent().unwrap()).unwrap();
            match kind {
                "directory" => fs::create_dir(&legacy).unwrap(),
                "absent" => {}
                _ => {
                    fs::write(&legacy, if kind == "nonempty" { "{}" } else { "" }).unwrap();
                    if kind == "empty_readonly" {
                        fs::set_permissions(&legacy, fs::Permissions::from_mode(0o444)).unwrap();
                    }
                }
            }
            let global = sandbox.home().join(".claude.json");
            if global_present {
                fs::write(&global, "{}").unwrap();
            }
            let expected = if expect_legacy { legacy } else { global };
            assert_eq!(
                global_config_path(&sandbox.env()),
                expected,
                "{kind} {global_present}"
            );
        }
    }
}
