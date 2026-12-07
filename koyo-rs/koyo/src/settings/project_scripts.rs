//! The commands a person keeps for a project, like its dev server or its tests.

use serde::{Deserialize, Serialize};

use crate::place::Key;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectScript {
    pub name: String,
    pub command: String,
}

/// The scripts of each project, by its key: a list, since a key is no name a map could be keyed
/// by.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ProjectScripts(Vec<ScriptsOf>);

/// A project's scripts.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct ScriptsOf {
    project: Key,
    scripts: Vec<ProjectScript>,
}

impl ProjectScripts {
    pub fn of(&self, project: &Key) -> &[ProjectScript] {
        let at = self.at(project);
        at.map_or(&[], |at| self.0[at].scripts.as_slice())
    }

    pub fn add(&mut self, project: Key, script: ProjectScript) {
        match self.at(&project) {
            Some(at) => self.0[at].scripts.push(script),
            None => self.0.push(ScriptsOf {
                project,
                scripts: vec![script],
            }),
        }
    }

    /// Takes away the project's script at `at`, and the project's entry with its last one.
    pub fn remove(&mut self, project: &Key, at: usize) {
        let Some(entry) = self.at(project) else {
            return;
        };
        let scripts = &mut self.0[entry].scripts;
        if at < scripts.len() {
            scripts.remove(at);
        }
        if scripts.is_empty() {
            self.0.remove(entry);
        }
    }

    fn at(&self, project: &Key) -> Option<usize> {
        self.0.iter().position(|of| of.project == *project)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scripts_are_kept_by_project_and_go_with_the_last_of_them() {
        let key = |root: &str| crate::place::Seat::here(root).stand_in_key();
        let (one, two) = (&key("/one"), &key("/two"));
        let script = |name: &str| ProjectScript {
            name: name.to_owned(),
            command: "true".to_owned(),
        };
        let mut scripts = ProjectScripts::default();
        scripts.add(one.clone(), script("a"));
        scripts.add(one.clone(), script("b"));
        assert_eq!(scripts.of(one).len(), 2);
        assert!(scripts.of(two).is_empty());
        scripts.remove(one, 0);
        assert_eq!(scripts.of(one), [script("b")]);
        scripts.remove(one, 5);
        assert_eq!(scripts.of(one), [script("b")]);
        scripts.remove(one, 0);
        assert_eq!(scripts, ProjectScripts::default());
    }
}
