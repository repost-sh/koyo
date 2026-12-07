//! Spaces (`docs/sidebar.md` 4, 9): the sidebar shows the projects of one space at a time, in the
//! window's one theme. Each project is in exactly one space, in the order the sidebar lists it,
//! and there's always a space. What a project is called and shows as in Koyo, whatever its
//! folder, the order of its worktrees in the sidebar and whether they're folded away, are kept
//! here too. All of it lives in the settings file. A project is known by its key and a worktree by
//! its id, whatever host holds them (`docs/hosts.md` 3.1, 3.2): a space lets go of a project only
//! once every host that held it was heard without it (`workspace_service::Heard`).

use serde::{Deserialize, Serialize};

use crate::place::{Key, WorktreeId};
use crate::settings::Settings;
use crate::workspace_service::Heard;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Space {
    /// What it's known by whatever its place among the spaces, which a space deleted before it
    /// changes: the pages open in it that are no project's go by it (`docs/sidebar.md` 11).
    /// None, 0, until the spaces are next put right, which gives it one.
    pub id: u64,
    pub name: String,
    /// Its projects, by key, in the order its tiles show them.
    pub projects: Vec<Key>,
    /// The project it shows, so coming back to the space comes back to it.
    pub selected: Option<Key>,
}

impl Default for Space {
    fn default() -> Self {
        Space::named("Space 1")
    }
}

impl Space {
    pub fn named(name: impl Into<String>) -> Self {
        Space {
            id: 0,
            name: name.into(),
            projects: Vec::new(),
            selected: None,
        }
    }

    /// The project it shows: the one it showed last, its first otherwise; none while it has none.
    pub fn shown_project(&self) -> Option<&Key> {
        self.selected.as_ref().or_else(|| self.projects.first())
    }

    pub fn holds(&self, project: &Key) -> bool {
        self.projects.contains(project)
    }
}

/// How a project's worktrees show in the sidebar (`docs/layout.md`, Sidebar).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectLook {
    /// The project, by its key.
    pub project: Key,
    /// Its worktrees in the order the person dragged them into, by their ids; the hosts' order
    /// until they do, and for any a host lists that isn't here, after these.
    #[serde(default)]
    pub worktrees: Vec<WorktreeId>,
    /// Whether its worktrees are folded away under its row in the sidebar.
    #[serde(default)]
    pub folded: bool,
}

impl ProjectLook {
    fn is_empty(&self) -> bool {
        self.worktrees.is_empty() && !self.folded
    }
}

/// What happens to the projects of a space that's deleted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Leftovers {
    /// They go to the space with this id.
    MoveTo(u64),
    /// They're taken out of Koyo.
    Remove,
}

impl Settings {
    /// Puts the spaces right as the file was read, before any host was heard from: there's a
    /// space, one is shown, and each has an id of its own.
    pub fn put_spaces_right(&mut self) {
        if self.spaces.is_empty() {
            self.spaces.push(Space::default());
        }
        self.space = self.space.min(self.spaces.len() - 1);
        self.name_spaces();
    }

    /// Puts the spaces right after the projects changed: as [`Self::put_spaces_right`] does, and
    /// each project is in one space exactly. A project the window lists (`listed`) that no space
    /// holds joins the space shown, last; one no host holds any longer, as `heard` says, leaves
    /// its space, and its look goes; one a host not heard from yet holds stays where it is.
    pub fn reconcile_spaces(&mut self, listed: &[Key], heard: &Heard) {
        self.put_spaces_right();
        let kept = |project: &Key| listed.contains(project) || heard.keeps(project);
        let mut seen: Vec<Key> = Vec::new();
        for space in &mut self.spaces {
            space.projects.retain(|project| {
                let keep = kept(project) && !seen.contains(project);
                if keep {
                    seen.push(project.clone());
                }
                keep
            });
            if (space.selected.as_ref()).is_some_and(|selected| !space.projects.contains(selected))
            {
                space.selected = space.projects.first().cloned();
            }
        }
        let homeless: Vec<Key> = (listed.iter())
            .filter(|project| !seen.contains(project))
            .cloned()
            .collect();
        let shown = &mut self.spaces[self.space];
        shown.projects.extend(homeless);
        if shown.selected.is_none() {
            shown.selected = shown.projects.first().cloned();
        }
        self.project_looks
            .retain(|look| kept(&look.project) && !look.is_empty());
    }

    /// Orders each space's projects as the window lists them (`listed`), so a project moved in
    /// the window moves in its space too: the order the sidebar shows them in next time. Those
    /// the window doesn't list, of a host not heard from yet, come after, in the order they had.
    pub fn order_spaces(&mut self, listed: &[Key]) {
        for space in &mut self.spaces {
            (space.projects).sort_by_key(|project| {
                listed.iter().position(|held| held == project).unwrap_or(usize::MAX)
            });
        }
    }

    /// Gives each space that has none, or another's, an id of its own: one more than the
    /// highest there is, in the order of the spaces, so a file from before ids gets the same
    /// ones each time it's read.
    fn name_spaces(&mut self) {
        let mut taken: Vec<u64> = Vec::new();
        let mut next = self.spaces.iter().map(|space| space.id).max().unwrap_or(0);
        for space in &mut self.spaces {
            if space.id == 0 || taken.contains(&space.id) {
                next += 1;
                space.id = next;
            }
            taken.push(space.id);
        }
    }

    /// The id of the space the sidebar shows; none of any space's, 0, with none shown.
    pub fn shown_space_id(&self) -> u64 {
        self.shown_space().map_or(0, |space| space.id)
    }

    /// The space the sidebar shows.
    pub fn shown_space(&self) -> Option<&Space> {
        self.spaces.get(self.space)
    }

    /// The project the space the sidebar shows shows; none while it has none.
    pub fn shown_project(&self) -> Option<&Key> {
        self.shown_space()?.shown_project()
    }

    /// Where the space holding `project` is in the list.
    pub fn space_of(&self, project: &Key) -> Option<usize> {
        self.spaces.iter().position(|space| space.holds(project))
    }

    /// Where the space with id `id` is in the list, whatever spaces moved or went since the id
    /// was taken.
    pub fn space_index(&self, id: u64) -> Option<usize> {
        self.spaces.iter().position(|space| space.id == id)
    }

    /// Moves `project` to the space at `to`, after its projects; the space it left shows another
    /// of its own.
    pub fn move_project(&mut self, project: &Key, to: usize) {
        if to >= self.spaces.len() || self.spaces[to].holds(project) {
            return;
        }
        for space in &mut self.spaces {
            space.projects.retain(|held| held != project);
            if space.selected.as_ref() == Some(project) {
                space.selected = space.projects.first().cloned();
            }
        }
        let space = &mut self.spaces[to];
        space.projects.push(project.clone());
        if space.selected.is_none() {
            space.selected = Some(project.clone());
        }
    }

    /// Adds a space after the others, named as the next one is, and gives back where it is.
    pub fn add_space(&mut self) -> usize {
        let name = self.next_space_name();
        self.spaces.push(Space::named(name));
        self.name_spaces();
        self.spaces.len() - 1
    }

    /// Moves the space at `from` to the place `to` among the spaces, those between closing up,
    /// as its mark is let go there; the space shown stays shown. The list's order is the one
    /// the settings file keeps. Nothing changes with no such place.
    pub fn move_space(&mut self, from: usize, to: usize) {
        if from >= self.spaces.len() || to >= self.spaces.len() {
            return;
        }
        let shown = self.shown_space_id();
        let space = self.spaces.remove(from);
        self.spaces.insert(to, space);
        if let Some(shown) = self.space_index(shown) {
            self.space = shown;
        }
    }

    /// "Space N", the lowest N no space is called.
    fn next_space_name(&self) -> String {
        (1..=self.spaces.len() + 1)
            .map(|n| format!("Space {n}"))
            .find(|name| self.spaces.iter().all(|space| &space.name != name))
            .unwrap_or_default()
    }

    /// Deletes the space with id `id`, its projects going as `leftovers` says, unless it's the
    /// last one; gives back the projects to take out of Koyo. The space shown stays shown, or
    /// the one before it once it's gone.
    pub fn delete_space(&mut self, id: u64, leftovers: Leftovers) -> Vec<Key> {
        let Some(index) = self.space_index(id).filter(|_| self.spaces.len() > 1) else {
            return Vec::new();
        };
        let projects = self.spaces[index].projects.clone();
        let removed = match leftovers {
            Leftovers::MoveTo(to) => {
                let Some(to) = self.space_index(to).filter(|to| *to != index) else {
                    return Vec::new();
                };
                for project in &projects {
                    self.move_project(project, to);
                }
                Vec::new()
            }
            Leftovers::Remove => projects,
        };
        self.spaces.remove(index);
        if self.space > index || self.space >= self.spaces.len() {
            self.space = self.space.saturating_sub(1);
        }
        removed
    }

    /// The order the person put `project`'s worktrees in, by their ids: none until they move one.
    pub fn worktree_order(&self, project: &Key) -> &[WorktreeId] {
        let look = self.look(project);
        look.map(|look| look.worktrees.as_slice())
            .unwrap_or_default()
    }

    /// Lists `project`'s worktrees in `order`, by their ids, from now on.
    pub fn set_worktree_order(&mut self, project: &Key, order: Vec<WorktreeId>) {
        self.look_mut(project).worktrees = order;
        self.drop_empty_look(project);
    }

    /// Whether `project`'s worktrees are folded away under its row in the sidebar.
    pub fn is_folded(&self, project: &Key) -> bool {
        self.look(project).is_some_and(|look| look.folded)
    }

    /// Folds `project`'s worktrees away under its name in the sidebar, or brings them back.
    pub fn toggle_folded(&mut self, project: &Key) {
        let look = self.look_mut(project);
        look.folded = !look.folded;
        self.drop_empty_look(project);
    }

    /// Whether anything's kept of a worktree of `project`'s that no host lists any longer, as
    /// `listed`: what `keep_worktrees` forgets.
    pub fn keeps_gone_worktrees(&self, project: &Key, listed: &[WorktreeId]) -> bool {
        let look = self.look(project);
        look.is_some_and(|look| look.worktrees.iter().any(|kept| !listed.contains(kept)))
    }

    /// Forgets the place of `project`'s worktrees no host lists any longer, as `listed`.
    pub fn keep_worktrees(&mut self, project: &Key, listed: &[WorktreeId]) {
        let Some(at) = self.look_at(project) else {
            return;
        };
        let look = &mut self.project_looks[at];
        look.worktrees.retain(|worktree| listed.contains(worktree));
        self.drop_empty_look(project);
    }

    fn look_at(&self, project: &Key) -> Option<usize> {
        (self.project_looks.iter()).position(|look| look.project == *project)
    }

    fn look(&self, project: &Key) -> Option<&ProjectLook> {
        Some(&self.project_looks[self.look_at(project)?])
    }

    /// `project`'s look, made with nothing to say if it has none.
    fn look_mut(&mut self, project: &Key) -> &mut ProjectLook {
        let at = self.look_at(project).unwrap_or_else(|| {
            self.project_looks.push(ProjectLook {
                project: project.clone(),
                worktrees: Vec::new(),
                folded: false,
            });
            self.project_looks.len() - 1
        });
        &mut self.project_looks[at]
    }

    fn drop_empty_look(&mut self, project: &Key) {
        (self.project_looks).retain(|look| look.project != *project || !look.is_empty());
    }
}

/// The projects' looks, as the settings file keeps them: a list, since a project's key is no name
/// a map could be keyed by.
pub type ProjectLooks = Vec<ProjectLook>;

#[cfg(test)]
mod tests;
