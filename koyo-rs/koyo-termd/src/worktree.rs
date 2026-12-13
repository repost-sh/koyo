//! Which checkout a path is in, read from `.git` without running git: the root, the
//! repository's main checkout and the branch; and the worktrees a selector names.
//! `docs/terminals.md` 5.2 and 5.5. A folder in a worktree's container is read there, through
//! Incus, never from the server's disk (`docs/cloud.md` C8).

use std::path::{Path, PathBuf};

use koyo_place::{Container, Place, Places};
use koyo_term_control::{ErrorCode, ErrorDetails, ProtocolError, Selector, WorktreeRef};

/// The worktree `path` is in, here or in a worktree's container, or `None` outside any
/// checkout.
pub fn discover(places: &Places, path: &Path) -> Option<WorktreeRef> {
    match places.of(path) {
        Place::Here => discover_here(path),
        Place::Container(container) => discover_in(&container, path),
    }
}

fn discover_here(path: &Path) -> Option<WorktreeRef> {
    let start = std::fs::canonicalize(path).ok()?;
    let root = start
        .ancestors()
        .find(|dir| dir.join(".git").exists())?
        .to_path_buf();
    let git_dir = git_dir(&root)?;
    let repo_main = main_checkout(&root, &git_dir);
    let head = std::fs::read_to_string(git_dir.join("HEAD")).ok();
    Some(WorktreeRef {
        path: root,
        repo_main,
        branch: head.as_deref().and_then(branch),
    })
}

/// [`discover`] in `container`, whose paths are taken as they're given: the first folder up
/// from `path` with a `.git`, a file naming the checkout's folder in the container's repository
/// (`docs/cloud.md` 3.2), or a folder of its own with a `HEAD`.
fn discover_in(container: &Container, path: &Path) -> Option<WorktreeRef> {
    let read = |path: &Path| {
        let bytes = container.read(path.to_str()?).ok()??;
        String::from_utf8(bytes).ok()
    };
    let (root, dot_git) = path.ancestors().find_map(|dir| {
        let dot_git = dir.join(".git");
        let found = match read(&dot_git) {
            Some(file) => Some(DotGit::File(file)),
            None => read(&dot_git.join("HEAD")).map(DotGit::Folder),
        };
        found.map(|found| (dir.to_path_buf(), found))
    })?;
    let (git_dir, head) = match dot_git {
        DotGit::File(file) => {
            let git_dir = linked(&root, &file)?;
            let head = read(&git_dir.join("HEAD"));
            (git_dir, head)
        }
        DotGit::Folder(head) => (root.join(".git"), Some(head)),
    };
    Some(WorktreeRef {
        repo_main: main_checkout(&root, &git_dir),
        path: root,
        branch: head.as_deref().and_then(branch),
    })
}

/// A checkout's `.git` in a container: the file a linked worktree has, or the `HEAD` of the
/// folder a repository's own checkout has.
enum DotGit {
    File(String),
    Folder(String),
}

/// The folder a linked worktree's `.git` file, `file`, names, from its checkout `root`.
fn linked(root: &Path, file: &str) -> Option<PathBuf> {
    let target = file.strip_prefix("gitdir:")?.trim();
    Some(root.join(target))
}

/// The folder holding the checkout's HEAD: `.git` itself, or the one a linked worktree's
/// `.git` file points at.
fn git_dir(root: &Path) -> Option<PathBuf> {
    let dot_git = root.join(".git");
    if dot_git.is_dir() {
        return Some(dot_git);
    }
    let text = std::fs::read_to_string(&dot_git).ok()?;
    std::fs::canonicalize(linked(root, &text)?).ok()
}

/// A linked worktree's git dir is `<main>/.git/worktrees/<name>`; anything else is its own main.
fn main_checkout(root: &Path, git_dir: &Path) -> PathBuf {
    let linked = git_dir
        .parent()
        .filter(|worktrees| {
            worktrees
                .file_name()
                .is_some_and(|name| name == "worktrees")
        })
        .and_then(Path::parent)
        .filter(|dot_git| dot_git.file_name().is_some_and(|name| name == ".git"))
        .and_then(Path::parent);
    linked.map_or_else(|| root.to_path_buf(), Path::to_path_buf)
}

/// The branch a `HEAD` file's text, `head`, is on; `None` when it's detached.
fn branch(head: &str) -> Option<String> {
    head.trim()
        .strip_prefix("ref: refs/heads/")
        .map(str::to_owned)
}

/// Every checkout of the repository whose main checkout is `repo_main`, the main one first. In
/// a container, the checkout alone: it is its repository's one worktree (`docs/cloud.md` 3.2),
/// and Incus's files API, which the place reads through, reads files, not folders.
pub fn project_worktrees(places: &Places, repo_main: &Path) -> Vec<WorktreeRef> {
    let mut found: Vec<WorktreeRef> = discover(places, repo_main).into_iter().collect();
    if matches!(places.of(repo_main), Place::Container(_)) {
        return found;
    }
    let Ok(entries) = std::fs::read_dir(repo_main.join(".git").join("worktrees")) else {
        return found;
    };
    for entry in entries.flatten() {
        let Ok(gitdir) = std::fs::read_to_string(entry.path().join("gitdir")) else {
            continue;
        };
        let Some(root) = Path::new(gitdir.trim()).parent() else {
            continue;
        };
        if let Some(worktree) = discover(places, root)
            && !found.iter().any(|known| known.path == worktree.path)
        {
            found.push(worktree);
        }
    }
    found
}

/// Whether `path` is `folder` or in it: absolute, with no `.` or `..` to leave it by.
pub fn inside(path: &Path, folder: &Path) -> bool {
    let plain = (path.components())
        .all(|part| matches!(part, std::path::Component::RootDir | std::path::Component::Normal(_)));
    path.is_absolute() && plain && path.starts_with(folder)
}

/// The worktree a selector means, from where the caller is and what the daemon knows.
pub fn resolve(
    places: &Places,
    selector: Option<&Selector>,
    cwd: Option<&Path>,
    known: &[WorktreeRef],
) -> Result<WorktreeRef, ProtocolError> {
    let discover = |path: &Path| discover(places, path);
    let current = || {
        cwd.and_then(discover).ok_or_else(|| {
            ProtocolError::new(
                ErrorCode::WorktreeRequired,
                "the caller isn't in a git checkout, so `worktree` has to say which one",
            )
        })
    };
    match selector {
        None | Some(Selector::Current) => current(),
        Some(Selector::Main) => {
            let here = current()?;
            discover(&here.repo_main)
                .ok_or_else(|| not_found(&here.repo_main.display().to_string()))
        }
        Some(Selector::Path(path)) => {
            let path = expand_home(path);
            discover(&path).ok_or_else(|| not_found(&path.display().to_string()))
        }
        Some(Selector::Branch(branch)) => pick(
            candidates(places, cwd, known),
            |worktree| worktree.branch.as_deref() == Some(branch),
            branch,
        ),
        Some(Selector::Name(name)) => pick(
            candidates(places, cwd, known),
            |worktree| {
                worktree
                    .path
                    .file_name()
                    .is_some_and(|folder| folder == name.as_str())
            },
            name,
        ),
    }
}

/// The caller's project's checkouts, then every checkout with terminals, without repeats.
fn candidates(places: &Places, cwd: Option<&Path>, known: &[WorktreeRef]) -> Vec<WorktreeRef> {
    let mut all = cwd
        .and_then(|cwd| discover(places, cwd))
        .map(|here| project_worktrees(places, &here.repo_main))
        .unwrap_or_default();
    for worktree in known {
        if !all.iter().any(|seen| seen.path == worktree.path) {
            all.push(worktree.clone());
        }
    }
    all
}

fn pick(
    candidates: Vec<WorktreeRef>,
    matches: impl Fn(&WorktreeRef) -> bool,
    wanted: &str,
) -> Result<WorktreeRef, ProtocolError> {
    let mut found: Vec<WorktreeRef> = candidates.into_iter().filter(matches).collect();
    match found.len() {
        0 => Err(not_found(wanted)),
        1 => found.pop().ok_or_else(|| not_found(wanted)),
        _ => Err(ProtocolError::new(
            ErrorCode::AmbiguousWorktree,
            format!("{wanted} names more than one checkout; use path:<path>"),
        )
        .with_details(ErrorDetails::Worktrees {
            paths: found.into_iter().map(|worktree| worktree.path).collect(),
        })),
    }
}

fn not_found(wanted: &str) -> ProtocolError {
    ProtocolError::new(
        ErrorCode::WorktreeNotFound,
        format!("no git checkout matches {wanted}"),
    )
}

fn expand_home(path: &Path) -> PathBuf {
    let Ok(rest) = path.strip_prefix("~") else {
        return path.to_path_buf();
    };
    dirs::home_dir().map_or_else(|| path.to_path_buf(), |home| home.join(rest))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    use koyo_incus::testing::Standin;
    use koyo_place::Layout;

    /// A main checkout and a linked worktree, laid out as git would, under `target/`.
    pub(crate) fn fake_repo(name: &str) -> PathBuf {
        let root = Path::new(env!("KOYO_TARGET_DIR"))
            .join("test-termd")
            .join(name);
        let _ = std::fs::remove_dir_all(&root);
        let main = root.join("main");
        let feat = root.join("feat");
        std::fs::create_dir_all(main.join(".git/worktrees/feat")).unwrap();
        std::fs::create_dir_all(feat.join("crates")).unwrap();
        std::fs::write(main.join(".git/HEAD"), "ref: refs/heads/main\n").unwrap();
        std::fs::write(
            main.join(".git/worktrees/feat/HEAD"),
            "ref: refs/heads/feat-x\n",
        )
        .unwrap();
        std::fs::write(
            main.join(".git/worktrees/feat/gitdir"),
            format!("{}/.git\n", feat.display()),
        )
        .unwrap();
        std::fs::write(
            feat.join(".git"),
            format!("gitdir: {}/.git/worktrees/feat\n", main.display()),
        )
        .unwrap();
        std::fs::canonicalize(root).unwrap()
    }

    #[test]
    fn discovers_a_linked_worktree_and_its_main() {
        let root = fake_repo("discover");
        let places = koyo_place::Site::server().places();
        let feat = discover(&places, &root.join("feat/crates")).unwrap();
        assert_eq!(feat.path, root.join("feat"));
        assert_eq!(feat.repo_main, root.join("main"));
        assert_eq!(feat.branch.as_deref(), Some("feat-x"));
        let main = discover(&places, &root.join("main")).unwrap();
        assert_eq!(main.repo_main, main.path);
        assert!(main.is_main());
        assert_eq!(discover(&places, Path::new("/")), None);
    }

    /// A folder in a worktree's container is read there, through Incus: the stand-in's
    /// containers are folders here, `web`'s checkout a worktree of the container's repository
    /// as a server's are (`docs/cloud.md` 3.2), `api`'s a repository's own.
    #[test]
    fn discovers_a_checkout_in_a_container_through_incus() {
        let standin = Standin::here("termd-worktree-in-container").unwrap();
        let root = standin.socket.with_file_name("layout");
        std::fs::create_dir(&root).unwrap();
        let root = std::fs::canonicalize(root).unwrap();
        let folder = |name: &str| root.join(name).into_os_string().into_string().unwrap();
        let layout = Layout {
            work: folder("work"),
            home: folder("home"),
            doors: None,
        };
        let (web, api) = (root.join("work/web"), root.join("work/api"));
        let repository = root.join("repository.git/worktrees/web");
        std::fs::create_dir_all(&repository).unwrap();
        std::fs::write(repository.join("HEAD"), "ref: refs/heads/fix-login\n").unwrap();
        std::fs::create_dir_all(web.join("src")).unwrap();
        let named = format!("gitdir: {}\n", repository.display());
        std::fs::write(web.join(".git"), named).unwrap();
        std::fs::create_dir_all(api.join(".git")).unwrap();
        std::fs::write(api.join(".git/HEAD"), "ref: refs/heads/main\n").unwrap();
        let places = Places::new(standin.client(), layout);

        let found = discover(&places, &web.join("src")).unwrap();
        let checkout = WorktreeRef {
            path: web.clone(),
            repo_main: web.clone(),
            branch: Some("fix-login".to_owned()),
        };
        assert_eq!(found, checkout);
        assert_eq!(project_worktrees(&places, &web), [checkout]);
        let api = discover(&places, &api).unwrap();
        assert_eq!((api.branch.as_deref(), api.is_main()), (Some("main"), true));
        let read = |path: &Path| {
            let path = path.to_str().unwrap();
            (standin.requests().iter()).any(|request| request.query("path").as_deref() == Some(path))
        };
        assert!(read(&web.join(".git")) && read(&repository.join("HEAD")));
    }

    #[test]
    fn lists_a_projects_worktrees_and_resolves_selectors() {
        let root = fake_repo("resolve");
        let places = koyo_place::Site::server().places();
        let listed = project_worktrees(&places, &root.join("main"));
        assert_eq!(listed.len(), 2);
        let cwd = root.join("feat/crates");
        assert_eq!(
            resolve(&places, None, Some(&cwd), &[]).unwrap().path,
            root.join("feat")
        );
        assert_eq!(
            resolve(&places, Some(&Selector::Main), Some(&cwd), &[])
                .unwrap()
                .path,
            root.join("main")
        );
        assert_eq!(
            resolve(&places, Some(&Selector::Branch("main".into())), Some(&cwd), &[])
                .unwrap()
                .path,
            root.join("main")
        );
        assert_eq!(
            resolve(&places, Some(&Selector::Name("feat".into())), Some(&cwd), &[])
                .unwrap()
                .path,
            root.join("feat")
        );
        assert_eq!(
            resolve(&places, Some(&Selector::Path(root.join("main"))), None, &[])
                .unwrap()
                .path,
            root.join("main")
        );
        assert_eq!(
            resolve(&places, None, None, &[]).unwrap_err().code,
            ErrorCode::WorktreeRequired
        );
        assert_eq!(
            resolve(&places, Some(&Selector::Branch("nope".into())), Some(&cwd), &[])
                .unwrap_err()
                .code,
            ErrorCode::WorktreeNotFound
        );
        let known = [discover(&places, &root.join("feat")).unwrap()];
        assert_eq!(
            resolve(&places, Some(&Selector::Branch("feat-x".into())), None, &known)
                .unwrap()
                .path,
            root.join("feat")
        );
    }
}
