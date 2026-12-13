//! Browsing profiles (`docs/browser.md` 15): what pages keep of the sites they visit, their
//! cookies, sign-ins, site storage and caches, apart from another profile's. Default is always
//! there: pages opened outside any project use it, and so does a project until it's put on
//! another. The person makes as many more as they like, in Settings → Browser or from a
//! project's Set Profile menu (`actions.rs`). A project's pages, in every worktree of it, use
//! its profile, and projects on the same profile share their sign-ins. A page asks
//! [`profile`](super::profile) which profile it's of, whichever way it's opened.
//!
//! An agent's pages, those an agent's tool opened and those they open, are signed in as the
//! person's are, of their project's profile; or, the person having them kept apart, of the
//! Agents profile, built in as Default is (`docs/browser.md` 15.7).
//!
//! They're kept in `browser-profiles.json` in the data folder, not in `settings.json`: a build
//! that doesn't know them writes the settings with only what it knows, and would take them
//! with it, and an agent's `settings_set` can't change what agents' pages are signed in as.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use gpui_kit::{App, Context, Global, Subscription};
use serde::{Deserialize, Serialize};

use crate::blocking::Blocking;
use crate::kept_file::{self, KeptFile};
use crate::place::Key;
use crate::place::before::Naming;
use crate::{settings, workspace_service};

mod actions;
mod carry;

pub use actions::{DeleteProfile, NewProfile, RenameProfile, SetAgentPages, handle_actions, menu};

/// Default's id: the folder the pages opened outside any project kept before profiles had
/// names, as `own` named it after what stood for no project then, so what they're signed in to
/// stays.
pub const DEFAULT: &str = "no-project-5131f9da27ba906e";

/// What Default is called. It can't be renamed or deleted.
pub const DEFAULT_NAME: &str = "Default";

/// The profile agents' pages use while the person keeps them apart from theirs: built in, never
/// renamed or deleted, and no project's to be put on.
pub const AGENTS: &str = "koyo-agents";

/// The profile the Editor's workbench is in (`crate::editor`): built in, no project's and no
/// page's of the person's or an agent's, and in no list of the profiles.
pub const EDITOR: &str = "koyo-editor";

/// What the Agents profile is called.
pub const AGENTS_NAME: &str = "Agents";

/// Who opened a page, which the profile it's of goes by: the person, or an agent's tool and
/// what the page it opened opens.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum By {
    #[default]
    Person,
    Agent,
}

/// What agents' pages are signed in as.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AgentPages {
    /// As the person's are: of their project's profile.
    #[default]
    Shared,
    /// As none of the person's are: of the Agents profile. A page the person opened is then
    /// theirs to let an agent use, in a worktree too (`docs/app-control.md` 5).
    Separate,
}

impl AgentPages {
    pub const ALL: [AgentPages; 2] = [AgentPages::Shared, AgentPages::Separate];

    pub fn label(self) -> &'static str {
        match self {
            AgentPages::Shared => "Signed in as you",
            AgentPages::Separate => "Separate",
        }
    }
}

const FILE: &str = "browser-profiles.json";
const SAVE_DELAY: Duration = Duration::from_millis(300);

/// A profile the person made, or one a project had of its own before profiles had names.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Profile {
    /// Its folder's name among the engine's profiles, kept whatever it's called.
    pub id: String,
    pub name: String,
}

/// The profiles besides Default, and the one each project's pages use, as the file keeps them.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Profiles {
    /// In the order they're listed.
    pub made: Vec<Profile>,
    /// The profile each project's pages use, by the project's key: a list, since a key is no
    /// name a map could be keyed by. A project not here is on Default.
    pub projects: Vec<OnProfile>,
    /// What agents' pages are signed in as; as the person's when the file says nothing.
    pub agents: AgentPages,
}

/// The profile a project's pages use.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OnProfile {
    pub project: Key,
    pub profile: String,
}

/// What a test that sets none up reads: no profile but Default.
static NONE: Profiles = Profiles {
    made: Vec::new(),
    projects: Vec::new(),
    agents: AgentPages::Shared,
};

/// The folder a project's pages kept before profiles had names: named after the project's
/// folder and its path, so a project brought over keeps its sign-ins.
pub fn own(project: &Path) -> String {
    let hash = project
        .to_string_lossy()
        .bytes()
        .fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
            (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
        });
    let name = project
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    format!("{}-{hash:016x}", slug(&name))
}

/// `name` as the start of a profile's folder: letters, digits and dashes, lower-case.
fn slug(name: &str) -> String {
    name.chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
        .take(24)
        .collect::<String>()
        .to_ascii_lowercase()
}

impl Profiles {
    /// The profile the pages of `project` use: the one it's on, Default when it's on none or on
    /// one that's gone.
    pub fn of(&self, project: &Key) -> &str {
        (self.projects.iter())
            .find(|on| on.project == *project)
            .map(|on| on.profile.as_str())
            .filter(|id| self.has(id))
            .unwrap_or(DEFAULT)
    }

    /// The profile a page opened for `project`, by `by`, uses: an agent's, while agents' pages
    /// are separate, the Agents profile; any other its project's (`of`), and one opened outside
    /// any project Default.
    pub fn page(&self, project: Option<&Key>, by: By) -> &str {
        if by == By::Agent && self.separate() {
            AGENTS
        } else {
            project.map_or(DEFAULT, |project| self.of(project))
        }
    }

    /// Whether agents' pages are kept apart from the person's, theirs then all the pages they
    /// opened.
    pub fn separate(&self) -> bool {
        self.agents == AgentPages::Separate
    }

    /// Whether there's a profile of this id, Default or one of those made.
    pub fn has(&self, id: &str) -> bool {
        id == DEFAULT || self.made.iter().any(|made| made.id == id)
    }

    /// Every profile, as `(id, name)`: Default, then those made, in their order.
    pub fn all(&self) -> impl Iterator<Item = (&str, &str)> {
        let made = (self.made.iter()).map(|made| (made.id.as_str(), made.name.as_str()));
        std::iter::once((DEFAULT, DEFAULT_NAME)).chain(made)
    }

    /// What the profile of this id is called, the Agents profile too; Default's name for one
    /// that's gone.
    pub fn name(&self, id: &str) -> &str {
        if id == AGENTS {
            return AGENTS_NAME;
        }
        (self.all().find(|(of, _)| *of == id)).map_or(DEFAULT_NAME, |(_, name)| name)
    }

    /// Those of `projects`, by key and name in the sidebar's order, on the profile of this id.
    pub fn on<'a>(
        &'a self,
        id: &'a str,
        projects: &'a [(Key, String)],
    ) -> impl Iterator<Item = &'a (Key, String)> + 'a {
        (projects.iter()).filter(move |(project, _)| self.of(project) == id)
    }

    /// Puts `project`'s pages on the profile of this id: Default's keeps nothing for it.
    pub fn set(&mut self, project: &Key, id: &str) {
        self.projects.retain(|on| on.project != *project);
        if id != DEFAULT {
            self.projects.push(OnProfile {
                project: project.clone(),
                profile: id.to_owned(),
            });
        }
    }

    /// Makes a profile called `name`, after the others, with a folder of its own that no
    /// profile had before: one deleted keeps its folder until the engine next starts. Its id.
    pub fn make(&mut self, name: &str) -> String {
        let since = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default();
        let mut stamp = since.as_nanos() as u64;
        let start = match slug(name) {
            slug if slug.is_empty() => "profile".to_owned(),
            slug => slug,
        };
        let id = loop {
            let id = format!("{start}-{stamp:016x}");
            if !self.has(&id) {
                break id;
            }
            stamp = stamp.wrapping_add(1);
        };
        let name = name.trim().to_owned();
        self.made.push(Profile {
            id: id.clone(),
            name,
        });
        id
    }

    /// Calls the profile of this id `name`. Default keeps its name, and no profile goes
    /// without one.
    pub fn rename(&mut self, id: &str, name: &str) {
        let name = name.trim();
        if name.is_empty() {
            return;
        }
        if let Some(profile) = self.made.iter_mut().find(|made| made.id == id) {
            name.clone_into(&mut profile.name);
        }
    }

    /// Takes the profile of this id off the list, the projects on it onto Default. Default
    /// can't go: it's none of those made.
    pub fn delete(&mut self, id: &str) {
        self.made.retain(|made| made.id != id);
        self.projects.retain(|on| on.profile != id);
    }

    /// Lists the profile each of `projects`, by its main checkout's folder, its key and its
    /// name, kept of its own before profiles had names, called as the project is, with the
    /// project on it: what a project's pages are signed in to stays. Only a profile that `kept`
    /// says has a folder is, so a project whose pages kept nothing starts on Default, as a new
    /// one does; a project on a profile already is left be.
    pub fn bring_over(
        &mut self,
        projects: &[(PathBuf, Key, String)],
        kept: impl Fn(&str) -> bool,
    ) {
        for (folder, project, name) in projects {
            let id = own(folder);
            let on = self.projects.iter().any(|on| on.project == *project);
            if on || self.has(&id) || !kept(&id) {
                continue;
            }
            self.made.push(Profile {
                id: id.clone(),
                name: name.clone(),
            });
            self.set(project, &id);
        }
    }
}

/// The profiles, and where they're kept: apart from them, so taking a write that's due changes
/// nothing those watching the profiles hear of.
struct Store {
    profiles: Profiles,
    file: RefCell<KeptFile>,
}

impl Global for Store {}

/// The profiles as they are now.
pub fn get(cx: &App) -> &Profiles {
    cx.try_global::<Store>()
        .map_or(&NONE, |store| &store.profiles)
}

/// Changes the profiles, which are kept a moment later; what lists them, Settings → Browser,
/// shows them anew, as the shell observes them, and the open pages of a project put on another
/// follow it (`Browsers::profiles_changed`).
pub fn update(cx: &mut App, change: impl FnOnce(&mut Profiles)) {
    let mut profiles = get(cx).clone();
    change(&mut profiles);
    if profiles == *get(cx) {
        return;
    }
    let store = cx.global_mut::<Store>();
    store.profiles = profiles;
    if store.file.get_mut().changed() {
        kept_file::write_later(cx, SAVE_DELAY, due);
    }
}

/// Calls `changed` whenever the profiles change, for as long as the subscription is kept.
pub fn on_change<V: 'static>(
    cx: &mut Context<V>,
    changed: impl FnMut(&mut V, &mut Context<V>) + 'static,
) -> Subscription {
    cx.observe_global::<Store>(changed)
}

/// Where to write the profiles, and their JSON, if a write is due, which then no longer is.
fn due(cx: &mut App) -> Option<(PathBuf, Vec<u8>)> {
    let store = cx.global::<Store>();
    let path = store.file.borrow_mut().take_due()?;
    Some((path, kept_file::encode(&store.profiles)?))
}

/// Reads the profiles from the data folder, carried over with what `naming` names if they're kept
/// as the builds before kept them; and picking one for a project needs no window.
pub(super) fn init(cx: &mut App, naming: &Naming<'_>, may: Blocking<'_>) {
    let path = settings::data_dir()
        .filter(|_| !cfg!(test))
        .map(|data| data.join(FILE));
    open(path, naming, may, cx);
    kept_file::write_on_quit(cx, due);
    actions::init(cx);
}

/// Takes up the profiles kept at `path`, carried over first with what `naming` names if they're
/// kept as the builds before kept them (`carry`); with none kept there yet, those the projects
/// this launch carried into this machine's service had of their own.
fn open(path: Option<PathBuf>, naming: &Naming<'_>, may: Blocking<'_>, cx: &mut App) {
    let carry = |value: &mut serde_json::Value| carry::carried(value, naming);
    let read = (path.as_deref()).and_then(|path| {
        let carried = workspace_service::carried(cx);
        (kept_file::read_carrying(path, carry, may))
            .or_else(|| carry::brought_over(path, carried, naming, may))
    });
    let profiles = read.unwrap_or_default();
    let file = RefCell::new(KeptFile::new(path));
    cx.set_global(Store { profiles, file });
}

#[cfg(test)]
mod tests;
