//! The fixed list (`docs/hosts.md` 5.2): for each harness, the files under the person's home
//! that are theirs, found as that harness finds them, and nothing else. Claude Code's folder
//! (`CLAUDE_CONFIG_DIR`, else `~/.claude`, as `koyo_accounts::paths` finds it) gives its
//! `CLAUDE.md`, `settings.json`, `skills/`, `agents/`, `commands/` and `output-styles/`, and its
//! global config the `mcpServers` alone; `OpenCode`'s (`$XDG_CONFIG_HOME/opencode`, else
//! `~/.config/opencode`) its `opencode.json` and `opencode.jsonc`; Antigravity's `~/.gemini` its
//! `antigravity-cli/settings.json` and `config/mcp_config.json`; Gemini's (`$GEMINI_CLI_HOME`,
//! else the home, plus `.gemini`) its `settings.json`. Never transcripts, history, caches,
//! backups, stored logins, or the plugins, which Claude Code installs itself from what
//! `settings.json` names. In `skills/`, the folders Claude Code's own sync of the person's
//! claude.ai skills owns, `synced`, `.trash` and `.staging`, are its copies and are never
//! carried; nor, anywhere in a listed folder, a `.git` folder or a `.DS_Store` file, which are a
//! repository's and the Finder's, not the person's harness configuration.
//!
//! The folders are where the person's login shell says (`koyo_daemon::login`), as
//! `CLAUDE_CONFIG_DIR` and the like are often set in an rc file, which a daemon's own
//! environment never read.
//!
//! A file is named `<harness>/<path under its folder>`, `claude/skills/x/SKILL.md`; the
//! `mcpServers` of Claude Code's global config `claude/mcpServers`. A name another device
//! records is taken only when it is on this list: it says a place under one of these folders
//! and nowhere else.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use koyo_accounts::{Env, Vars, paths};

/// The name of the record of the `mcpServers` of Claude Code's global config.
pub const MCP_SERVERS: &str = "claude/mcpServers";
/// Its key in the global config.
pub const MCP_SERVERS_KEY: &str = "mcpServers";

/// What is listed under a harness's folder.
enum Listed {
    File(&'static str),
    /// A folder, and the names in it that aren't carried.
    Folder(&'static str, &'static [&'static str]),
}

const CLAUDE: &[Listed] = &[
    Listed::File("CLAUDE.md"),
    Listed::File("settings.json"),
    Listed::Folder("skills", &["synced", ".trash", ".staging"]),
    Listed::Folder("agents", &[]),
    Listed::Folder("commands", &[]),
    Listed::Folder("output-styles", &[]),
];
const OPENCODE: &[Listed] = &[
    Listed::File("opencode.json"),
    Listed::File("opencode.jsonc"),
];
const ANTIGRAVITY: &[Listed] = &[
    Listed::File("antigravity-cli/settings.json"),
    Listed::File("config/mcp_config.json"),
];
const GEMINI: &[Listed] = &[Listed::File("settings.json")];
/// The names that are never carried wherever they are in a listed folder.
const NEVER: &[&str] = &[".git", ".DS_Store"];

/// Whether a file or folder called `name` in a listed folder is carried.
pub fn carried(name: &str) -> bool {
    !NEVER.contains(&name)
}

/// A harness: its word in a name, its folder on this machine, and what's listed in it.
struct Harness {
    word: &'static str,
    folder: PathBuf,
    listed: &'static [Listed],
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
    harnesses: [Harness; 4],
}

/// A listed file or folder, as a scan and a watch take it.
pub struct Entry {
    /// Its name, or for a folder the start of its files' names.
    pub name: String,
    pub path: PathBuf,
    /// For a folder, the names in it that aren't carried.
    pub folder: Option<&'static [&'static str]>,
}

/// What a name on the list is on this machine.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Place {
    /// A file at `path`; for one in a listed folder, that folder, which a removal empties
    /// folders up to and keeps.
    File { path: PathBuf, top: Option<PathBuf> },
    /// The `mcpServers` of Claude Code's global config.
    McpServers,
}

impl Place {
    /// The file it's in, in `home`.
    pub fn file(&self, home: &Home) -> PathBuf {
        match self {
            Place::File { path, .. } => path.clone(),
            Place::McpServers => home.global_config(),
        }
    }
}

impl Home {
    /// The home the login environment `login` of the user this process runs as says: `HOME`,
    /// `CLAUDE_CONFIG_DIR`, `XDG_CONFIG_HOME` and `GEMINI_CLI_HOME`. Claude Code's files are read
    /// with the accounts store of the data folder `data`, which nothing here writes.
    pub fn of(data: &Path, login: &[(OsString, OsString)]) -> Result<Home, String> {
        let var = |name: &str| {
            (login.iter())
                .find(|(key, _)| key == name)
                .and_then(|(_, value)| value.to_str())
                .filter(|value| !value.is_empty())
                .map(str::to_owned)
        };
        let vars = Vars {
            claude_config_dir: var("CLAUDE_CONFIG_DIR"),
            securestorage_config_dir: var("CLAUDE_SECURESTORAGE_CONFIG_DIR"),
            user: var("USER"),
        };
        let mut env = Env::system(data.join("claude-accounts"), vars)
            .map_err(|error| error.to_string())?;
        let home = var("HOME")
            .map(PathBuf::from)
            .filter(|home| home.is_absolute())
            .ok_or("the login environment's HOME isn't a folder")?;
        env.home = canonical(&home);
        let home = env.home.clone();
        let config = var("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .filter(|dir| dir.is_absolute())
            .unwrap_or_else(|| home.join(".config"));
        let gemini = var("GEMINI_CLI_HOME").map_or_else(|| home.clone(), PathBuf::from);
        let harness = |word, folder: PathBuf, listed| Harness {
            word,
            folder: canonical(&folder),
            listed,
        };
        let list = List {
            harnesses: [
                harness("claude", paths::claude_config_home(&env), CLAUDE),
                harness("opencode", config.join("opencode"), OPENCODE),
                harness("antigravity", home.join(".gemini"), ANTIGRAVITY),
                harness("gemini", gemini.join(".gemini"), GEMINI),
            ],
        };
        Ok(Home { list, env })
    }

    /// Claude Code's global config, as Claude Code picks it now.
    pub fn global_config(&self) -> PathBuf {
        canonical(&paths::global_config_path(&self.env))
    }
}

impl List {
    /// Every listed file and folder.
    pub fn entries(&self) -> impl Iterator<Item = Entry> + '_ {
        self.harnesses.iter().flat_map(|harness| {
            harness.listed.iter().map(|listed| match listed {
                Listed::File(path) => Entry {
                    name: format!("{}/{path}", harness.word),
                    path: harness.folder.join(path),
                    folder: None,
                },
                Listed::Folder(path, except) => Entry {
                    name: format!("{}/{path}", harness.word),
                    path: harness.folder.join(path),
                    folder: Some(except),
                },
            })
        })
    }

    /// What `name` is on this machine, if it's on the list.
    pub fn place(&self, name: &str) -> Option<Place> {
        if name == MCP_SERVERS {
            return Some(Place::McpServers);
        }
        let (word, rest) = name.split_once('/')?;
        let harness = self.harnesses.iter().find(|harness| harness.word == word)?;
        harness.listed.iter().find_map(|listed| match listed {
            Listed::File(path) => (rest == *path).then(|| Place::File {
                path: harness.folder.join(path),
                top: None,
            }),
            Listed::Folder(path, except) => {
                let within = rest.strip_prefix(path)?.strip_prefix('/')?;
                let first = within.split('/').next()?;
                let kept = within.split('/').all(carried) && !except.contains(&first);
                (relative(within) && kept).then(|| Place::File {
                    path: harness.folder.join(path).join(within),
                    top: Some(harness.folder.join(path)),
                })
            }
        })
    }
}

/// Whether `path` names a place below a folder and nowhere else: each part a name, none `.`
/// or `..`, none empty.
fn relative(path: &str) -> bool {
    path.split('/')
        .all(|part| !part.is_empty() && part != "." && part != "..")
}

/// `path` with its links resolved as far as it exists, the rest as written, so it reads as a
/// file system watch says the paths it reports.
pub fn canonical(path: &Path) -> PathBuf {
    let mut rest = Vec::new();
    let mut existing = path;
    loop {
        if let Ok(resolved) = existing.canonicalize() {
            return rest.iter().rev().fold(resolved, |path, part| path.join(part));
        }
        match (existing.parent(), existing.file_name()) {
            (Some(parent), Some(name)) => {
                rest.push(name.to_owned());
                existing = parent;
            }
            _ => return path.to_owned(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list() -> List {
        let harness = |word, dir: &str, listed| Harness {
            word,
            folder: PathBuf::from(format!("/h/{dir}")),
            listed,
        };
        List {
            harnesses: [
                harness("claude", ".claude", CLAUDE),
                harness("opencode", ".config/opencode", OPENCODE),
                harness("antigravity", ".gemini", ANTIGRAVITY),
                harness("gemini", ".gemini", GEMINI),
            ],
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
        assert_eq!(home.place("claude/mcpServers"), Some(Place::McpServers));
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
