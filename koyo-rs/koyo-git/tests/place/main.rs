//! Git where a checkout is in a container, against a stand-in Incus that runs each exec here
//! exactly as it's asked for (`docs/cloud.md` 9, "Places"): the container `web`'s checkout is a
//! real folder at its layout's path, a linked worktree of the container's own repository (3.2),
//! and git really runs there. Every exec runs as `koyo`, 1000/1000, in the folder it's about, its
//! environment given through a file its first step reads, none in the request and none of it on
//! a command line. Looking at files there takes
//! GNU's `stat`, which a container has and macOS hasn't, so those tests run in Linux alone
//! (`script/linux`).

#![expect(clippy::unwrap_used, reason = "a test fails loudly at the step that broke")]

#[path = "../common/mod.rs"]
mod common;

mod calls;
#[cfg(target_os = "linux")]
mod files;

use std::path::{Path, PathBuf};

use common::git;
use koyo_git::Place;
use koyo_incus::testing::Standin;
use koyo_place::{Layout, Places};

/// The container `web`: its repository, and its checkout `<work>/web` of `main`, two commits
/// long; the checkout's place, and the stand-in it's reached through.
struct Web {
    standin: Standin,
    repository: PathBuf,
    checkout: PathBuf,
    place: Place,
    /// `main`'s commits: the first, and its tip.
    commits: [String; 2],
}

fn web(name: &str) -> Web {
    let standin = Standin::here(name).unwrap();
    let root = common::scratch(name);
    let folder = |name: &str| {
        let folder = root.join(name);
        std::fs::create_dir_all(&folder).unwrap();
        spelled(&folder)
    };
    let layout = Layout {
        work: folder("work"),
        home: folder("home"),
        doors: None,
    };
    let seed = PathBuf::from(folder("seed"));
    git(&seed, &["init", "--quiet", "-b", "main"]);
    std::fs::write(seed.join(".gitignore"), ".env\ntrees/\n").unwrap();
    git(&seed, &["add", "--all"]);
    git(&seed, &["commit", "--quiet", "-m", "first"]);
    std::fs::write(seed.join("app.txt"), "app\n").unwrap();
    git(&seed, &["add", "--all"]);
    git(&seed, &["commit", "--quiet", "-m", "second"]);
    git(&root, &["clone", "--quiet", "--bare", "seed", "repository.git"]);
    let repository = root.join("repository.git");
    let checkout = Path::new(&layout.work).join("web");
    git(&repository, &["worktree", "add", "--quiet", &spelled(&checkout), "main"]);
    let commit = |name: &str| git(&seed, &["rev-parse", name]).trim().to_owned();
    let commits = [commit("main~1"), commit("main")];
    let place = Places::new(standin.client(), layout).of(&checkout);
    assert!(matches!(&place, Place::Container(container) if container.name() == "web"));
    if let Place::Container(container) = &place {
        container.make_records().unwrap();
    }
    Web {
        standin,
        repository,
        checkout,
        place,
        commits,
    }
}

impl Web {
    /// How many execs the stand-in was asked for so far.
    fn execs(&self) -> usize {
        self.standin.execs().len()
    }

    /// The folders the execs from the `from`th on ran in, in order; each exec, as every one
    /// must, in `web` as `koyo`, 1000/1000.
    fn ran_in(&self, from: usize) -> Vec<String> {
        let execs = self.standin.execs();
        for exec in &execs {
            let ran = (exec.instance.as_str(), exec.user, exec.group);
            assert_eq!(ran, ("web", 1000, 1000), "{exec:?}");
        }
        execs[from..].iter().map(|exec| exec.cwd.clone()).collect()
    }
}

fn spelled(path: &Path) -> String {
    path.to_str().unwrap().to_owned()
}
