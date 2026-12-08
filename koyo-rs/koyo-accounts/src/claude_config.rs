//! Claude Code's global config (`paths::global_config_path`) one key at a time, for what keeps a
//! key of it the same on every device of the pool (`docs/hosts.md` 5.2: the gateway's
//! `mcpServers`). A key is read as Claude Code left the file, and written as Claude Code writes
//! it: the file read again and the key set or taken out under its config lock
//! (`claude_locks`), every other key kept as it was and where it was, and the whole published
//! through a link there (`fsutil`).

use std::io::ErrorKind;

use serde_json::{Map, Value};

use crate::claude_locks::claude_config_lock;
use crate::{AccountsError, Env, Result, fsutil, paths};

/// The value of `key` in the global config; `None` when the file or the key isn't there.
///
/// # Errors
/// A config that can't be read or isn't a JSON object: what it says of the key isn't known.
pub fn read_key(env: &Env, key: &str) -> Result<Option<Value>> {
    Ok(read(env)?.and_then(|mut config| config.remove(key)))
}

/// Sets `key` of the global config to `value`, or takes it out for `None`, under Claude Code's
/// config lock; the file is made when a value is set and there's none. A key that already says
/// `value` leaves the file as it is.
///
/// # Errors
/// The lock that stayed held; a config that can't be read or isn't a JSON object, which is
/// left as it is; the write's.
pub fn write_key(env: &Env, key: &str, value: Option<Value>) -> Result<()> {
    let _lock = claude_config_lock(env, None)?;
    let mut config = read(env)?.unwrap_or_default();
    let changed = match value {
        Some(value) => config.insert(key.to_owned(), value.clone()).as_ref() != Some(&value),
        None => config.remove(key).is_some(),
    };
    if !changed {
        return Ok(());
    }
    let path = paths::global_config_path(env);
    let text = serde_json::to_string_pretty(&Value::Object(config))
        .map_err(|error| AccountsError::Config(format!("{}: {error}", path.display())))?;
    fsutil::atomic_write(env, &path, text.as_bytes())
}

/// The global config as a JSON object; `None` when there's no file.
fn read(env: &Env) -> Result<Option<Map<String, Value>>> {
    let path = paths::global_config_path(env);
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
        Err(error) => {
            return Err(AccountsError::io(format!("reading {}", path.display()), error));
        }
    };
    match serde_json::from_str(&text) {
        Ok(Value::Object(config)) => Ok(Some(config)),
        Ok(_) => Err(AccountsError::Config(format!(
            "{} isn't a JSON object",
            path.display()
        ))),
        Err(error) => Err(AccountsError::Config(format!("{}: {error}", path.display()))),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::claude_locks::config_lock_dir;
    use crate::testing::Sandbox;

    #[test]
    fn a_key_set_and_taken_out_leaves_every_other_key_as_it_was_and_where_it_was() {
        let sandbox = Sandbox::new();
        let env = sandbox.env();
        let path = paths::global_config_path(&env);
        assert_eq!(read_key(&env, "mcpServers").unwrap(), None);
        write_key(&env, "mcpServers", Some(json!({"a": {"command": "a"}}))).unwrap();
        assert_eq!(
            read_key(&env, "mcpServers").unwrap(),
            Some(json!({"a": {"command": "a"}}))
        );
        std::fs::write(
            &path,
            r#"{"z": 1, "mcpServers": {"a": {}}, "oauthAccount": {"emailAddress": "x"}}"#,
        )
        .unwrap();
        write_key(&env, "mcpServers", Some(json!({"b": {"command": "b"}}))).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        let keys: Vec<String> = serde_json::from_str::<Map<String, Value>>(&text)
            .unwrap()
            .keys()
            .cloned()
            .collect();
        assert_eq!(keys, ["z", "mcpServers", "oauthAccount"]);
        write_key(&env, "mcpServers", None).unwrap();
        let config: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(config, json!({"z": 1, "oauthAccount": {"emailAddress": "x"}}));
        assert!(!config_lock_dir(&env).exists());
    }

    #[test]
    fn a_config_that_isnt_an_object_is_neither_read_nor_written() {
        let sandbox = Sandbox::new();
        let env = sandbox.env();
        let path = paths::global_config_path(&env);
        std::fs::write(&path, "[1, 2").unwrap();
        assert!(read_key(&env, "mcpServers").is_err());
        assert!(write_key(&env, "mcpServers", None).is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "[1, 2");
    }
}
