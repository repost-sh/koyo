//! The fixed list (`docs/hosts.md` 5.2): for each harness (`koyo_chat_api::harness::Harness`),
//! the files in its folders that are the person's, found as that harness finds them, and nothing
//! else. Claude Code's folder (`CLAUDE_CONFIG_DIR`, else `~/.claude`, as `koyo_accounts::paths`
//! finds it) gives its `CLAUDE.md`, `settings.json`, `skills/`, `agents/`, `commands/` and
//! `output-styles/`, and its global config the `mcpServers` alone; `OpenCode`'s
//! (`OPENCODE_CONFIG_DIR`, else `$XDG_CONFIG_HOME/opencode`, else `~/.config/opencode`) its
//! `opencode.json` and `opencode.jsonc`; Antigravity's `~/.gemini` its
//! `antigravity-cli/settings.json` and `config/mcp_config.json`; Gemini's (`$GEMINI_CLI_HOME`,
//! else the home, plus `.gemini`) its `settings.json`; `SpaceXSI`'s (`$GROK_HOME`, else `~/.grok`)
//! its `config.toml` alone, never `auth.json` or other stored logins. Never transcripts, history, caches,
//! backups, stored logins, or the plugins, which Claude Code installs itself from what
//! `settings.json` names. In `skills/`, the folders Claude Code's own sync of the person's
//! claude.ai skills owns, `synced`, `.trash` and `.staging`, are its copies and are never carried;
//! nor, anywhere in a listed folder, a `.git` folder or a `.DS_Store` file, which are a
//! repository's and the Finder's, not the person's harness configuration.
//!
//! The folders are where an environment says: on a main machine the person's login shell's
//! (`koyo_daemon::login`), as `CLAUDE_CONFIG_DIR` and the like are often set in an rc file, which
//! a daemon's own environment never read; on a host what a process started there is given, Koyo's
//! copies' own folders (`koyo_daemon::harnesses::Copies`), for the harnesses a host has.
//!
//! A file is named `<harness>/<path under its folder>`, `claude/skills/x/SKILL.md`; a key of a
//! file the harness shares with other programs, as `mcpServers` of Claude Code's global config,
//! `<harness>/<key>`. A record of it is named so after the main machine it's on. A name is a
//! place only when it is on this list: it says a place under one of these folders and nowhere
//! else.

use std::ffi::OsString;
use std::path::PathBuf;

use koyo_accounts::{Env, Vars, claude_config, paths};
use koyo_chat_api::harness::Harness;
use serde_json::Value;

use crate::watch::canonical;

/// What is listed under a harness's folder.
enum Listed {
    File(&'static str),
    /// A folder, and the names in it that aren't carried.
    Folder(&'static str, &'static [&'static str]),
    /// A key of a file the harness shares with other programs, the rest of which isn't carried.
    Key { file: KeyedFile, key: &'static str },
}

/// A JSON file a harness shares with other programs, of which only some keys are listed: read and
/// written a key at a time, as the harness does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyedFile {
    /// Claude Code's global config, which holds its login and its state too
    /// (`koyo_accounts::claude_config`).
    ClaudeGlobalConfig,
}

impl KeyedFile {
    /// Where it is in `env`, as the harness picks it now.
    pub fn path(self, env: &Env) -> PathBuf {
        match self {
            KeyedFile::ClaudeGlobalConfig => canonical(&paths::global_config_path(env)),
        }
    }

    /// Everywhere it may be in `env`, as written, which a watch watches, so a move from one to
    /// another, or of a link there, is seen.
    pub fn sought(self, env: &Env) -> Vec<PathBuf> {
        match self {
            KeyedFile::ClaudeGlobalConfig => {
                paths::global_config_sought_in(&env.home, &env.vars).into()
            }
        }
    }

    /// The value of `key` in it; `None` when the file or the key isn't there.
    pub fn read(self, env: &Env, key: &str) -> Result<Option<Value>, String> {
        match self {
            KeyedFile::ClaudeGlobalConfig => claude_config::read_key(env, key)
                .map_err(|error| format!("couldn't read Claude Code's global config: {error}")),
        }
    }

    /// Sets `key` in it to `value`, or takes it out for `None`, every other key as it was.
    pub fn write(self, env: &Env, key: &str, value: Option<Value>) -> Result<(), String> {
        match self {
            KeyedFile::ClaudeGlobalConfig => {
                claude_config::write_key(env, key, value).map_err(|error| error.to_string())
            }
        }
    }
}

/// What's listed under `harness`'s folder.
const fn listed(harness: Harness) -> &'static [Listed] {
    match harness {
        Harness::Claude => &[
            Listed::File("CLAUDE.md"),
            Listed::File("settings.json"),
            Listed::Folder("skills", &["synced", ".trash", ".staging"]),
            Listed::Folder("agents", &[]),
            Listed::Folder("commands", &[]),
            Listed::Folder("output-styles", &[]),
            Listed::Key {
                file: KeyedFile::ClaudeGlobalConfig,
                key: "mcpServers",
            },
        ],
        Harness::Opencode => &[
            Listed::File("opencode.json"),
            Listed::File("opencode.jsonc"),
        ],
        Harness::Antigravity => &[
            Listed::File("antigravity-cli/settings.json"),
            Listed::File("config/mcp_config.json"),
        ],
        Harness::Gemini => &[Listed::File("settings.json")],
        Harness::Grok => &[Listed::File("config.toml")],
    }
}

/// The names that are never carried wherever they are in a listed folder.
const NEVER: &[&str] = &[".git", ".DS_Store"];

/// Whether a file or folder called `name` in a listed folder is carried.
pub fn carried(name: &str) -> bool {
    !NEVER.contains(&name)
}

/// The person's home as the harnesses find their files in it.
pub struct Home {
    pub list: List,
    /// The machine as `koyo_accounts` reads and writes Claude Code's files: its global config,
    /// under its lock, and every file written through a link there.
    pub env: Env,
}

/// The harnesses' folders on this machine, with what's listed in each.
pub struct List {
    folders: Vec<(Harness, PathBuf)>,
}

/// A listed file, folder or key, as a scan and a watch take it.
pub struct Entry {
    /// Its name, or for a folder the start of its files' names.
    pub name: String,
    pub is: Is,
}

/// What a listed [`Entry`] is on this machine.
pub enum Is {
    File(PathBuf),
    /// A folder, and the names in it that aren't carried.
    Folder(PathBuf, &'static [&'static str]),
    Key(KeyedFile, &'static str),
}

/// What a name on the list is on this machine.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Place {
    /// A file at `path`; for one in a listed folder, that folder, which a removal empties
    /// folders up to and keeps.
    File { path: PathBuf, top: Option<PathBuf> },
    /// `key` of `file`.
    Key { file: KeyedFile, key: &'static str },
}

impl Place {
    /// The file it's in, in `home`.
    pub fn file(&self, home: &Home) -> PathBuf {
        match self {
            Place::File { path, .. } => path.clone(),
            Place::Key { file, .. } => file.path(&home.env),
        }
    }
}

impl Home {
    /// The folders of `harnesses` as the environment `environment` of the user this process
    /// runs as says: `HOME`, `OPENCODE_CONFIG_DIR`, `XDG_CONFIG_HOME`, `GEMINI_CLI_HOME` and
    /// Claude Code's variables. An error when `HOME`, Claude Code's folder or the variable that
    /// names the folder of one of `harnesses` isn't an absolute path: a harness started where
    /// it's set finds a relative one from the folder it starts in, so it names no one folder.
    pub fn of(environment: &[(OsString, OsString)], harnesses: &[Harness]) -> Result<Home, String> {
        let var = |name: &str| {
            (environment.iter())
                .find(|(key, _)| key == name)
                .and_then(|(_, value)| value.to_str())
                .filter(|value| !value.is_empty())
                .map(PathBuf::from)
        };
        let mut env = Vars::of_login(environment)
            .and_then(Env::system)
            .map_err(|error| error.to_string())?;
        let home = var("HOME")
            .filter(|home| home.is_absolute())
            .ok_or("the login environment's HOME isn't a folder")?;
        env.home = canonical(&home);
        let home = env.home.clone();
        let absolute = |name: &str| match var(name) {
            Some(dir) if !dir.is_absolute() => Err(format!(
                "the login environment's {name}, {}, isn't an absolute path",
                dir.display()
            )),
            named => Ok(named),
        };
        let folder = |harness: &Harness| {
            let folder = match harness {
                Harness::Claude => paths::claude_config_home(&env),
                Harness::Opencode => absolute("OPENCODE_CONFIG_DIR")?.unwrap_or_else(|| {
                    let config = var("XDG_CONFIG_HOME").filter(|dir| dir.is_absolute());
                    config.unwrap_or_else(|| home.join(".config")).join("opencode")
                }),
                Harness::Antigravity => home.join(".gemini"),
                Harness::Gemini => absolute("GEMINI_CLI_HOME")?
                    .unwrap_or_else(|| home.clone())
                    .join(".gemini"),
                Harness::Grok => absolute("GROK_HOME")?.unwrap_or_else(|| home.join(".grok")),
            };
            Ok((*harness, canonical(&folder)))
        };
        let list = List {
            folders: harnesses.iter().map(folder).collect::<Result<_, String>>()?,
        };
        Ok(Home { list, env })
    }
}

impl List {
    /// Every listed file, folder and key.
    pub fn entries(&self) -> impl Iterator<Item = Entry> + '_ {
        self.folders.iter().flat_map(|(harness, folder)| {
            listed(*harness).iter().map(|listed| match listed {
                Listed::File(path) => Entry {
                    name: format!("{}/{path}", harness.word()),
                    is: Is::File(folder.join(path)),
                },
                Listed::Folder(path, except) => Entry {
                    name: format!("{}/{path}", harness.word()),
                    is: Is::Folder(folder.join(path), except),
                },
                Listed::Key { file, key } => Entry {
                    name: format!("{}/{key}", harness.word()),
                    is: Is::Key(*file, key),
                },
            })
        })
    }

    /// What `name` is on this machine, if it's on the list.
    pub fn place(&self, name: &str) -> Option<Place> {
        let (word, rest) = name.split_once('/')?;
        let (harness, folder) = self.folders.iter().find(|(harness, _)| harness.word() == word)?;
        listed(*harness).iter().find_map(|listed| match listed {
            Listed::File(path) => (rest == *path).then(|| Place::File {
                path: folder.join(path),
                top: None,
            }),
            Listed::Folder(path, except) => {
                let within = rest.strip_prefix(path)?.strip_prefix('/')?;
                let first = within.split('/').next()?;
                let kept = within.split('/').all(carried) && !except.contains(&first);
                (relative(within) && kept).then(|| Place::File {
                    path: folder.join(path).join(within),
                    top: Some(folder.join(path)),
                })
            }
            Listed::Key { file, key } => (rest == *key).then_some(Place::Key {
                file: *file,
                key,
            }),
        })
    }
}

/// Whether `path` names a place below a folder and nowhere else: each part a name, none `.`
/// or `..`, none empty.
fn relative(path: &str) -> bool {
    path.split('/')
        .all(|part| !part.is_empty() && part != "." && part != "..")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list() -> List {
        let folder = |harness, dir: &str| (harness, PathBuf::from(format!("/h/{dir}")));
        List {
            folders: vec![
                folder(Harness::Claude, ".claude"),
                folder(Harness::Antigravity, ".gemini"),
                folder(Harness::Gemini, ".gemini"),
                folder(Harness::Grok, ".grok"),
                folder(Harness::Opencode, ".config/opencode"),
            ],
        }
    }

    #[test]
    fn a_relative_opencode_or_gemini_folder_in_the_environment_is_refused() {
        for (name, harness) in [
            ("OPENCODE_CONFIG_DIR", Harness::Opencode),
            ("GEMINI_CLI_HOME", Harness::Gemini),
            ("GROK_HOME", Harness::Grok),
        ] {
            let environment = [("HOME", "/h"), (name, "relative/folder")]
                .map(|(key, value)| (OsString::from(key), OsString::from(value)));
            let home = Home::of(&environment, &[harness]);
            assert!(home.is_err(), "{name} was taken relative");
        }
    }

    #[test]
    fn a_name_is_a_place_only_when_it_is_on_the_list() {
        let home = list();
        let file = |path: &str, top: Option<&str>| {
            Some(Place::File {
                path: PathBuf::from(path),
                top: top.map(PathBuf::from),
            })
        };
        assert_eq!(
            home.place("claude/mcpServers"),
            Some(Place::Key {
                file: KeyedFile::ClaudeGlobalConfig,
                key: "mcpServers",
            })
        );
        assert_eq!(
            home.place("claude/settings.json"),
            file("/h/.claude/settings.json", None)
        );
        assert_eq!(
            home.place("claude/skills/x/SKILL.md"),
            file("/h/.claude/skills/x/SKILL.md", Some("/h/.claude/skills"))
        );
        assert_eq!(
            home.place("antigravity/config/mcp_config.json"),
            file("/h/.gemini/config/mcp_config.json", None)
        );
        for refused in [
            "claude/history.jsonl",
            "claude/projects/p/t.jsonl",
            "claude/plugins/installed_plugins.json",
            "claude/skills/synced/o_a/x/SKILL.md",
            "claude/skills/.trash/x/SKILL.md",
            "claude/skills/x/.git/HEAD",
            "claude/skills/.git/config",
            "claude/agents/.DS_Store",
            "claude/skills/x/.DS_Store",
            "claude/skills/../../.ssh/authorized_keys",
            "claude/skills/x/../../../.ssh/authorized_keys",
            "claude/skills//x",
            "claude/skills/./x",
            "claude/skills",
            "claude/skills/",
            "codex/config.toml",
            "gemini/antigravity-cli/settings.json",
        ] {
            assert_eq!(home.place(refused), None, "{refused}");
        }
    }
}
