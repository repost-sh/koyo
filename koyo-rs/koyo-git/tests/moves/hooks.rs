//! No program of the person's runs in a move (`docs/hosts.md` 12): neither a hook in a hooks
//! folder, nor one their config defines, nor the file system monitor their config names.

use std::os::unix::fs::PermissionsExt as _;

use super::*;

/// Every hook git runs in a repository of its own, by the name it looks for.
const HOOKS: [&str; 21] = [
    "applypatch-msg",
    "pre-applypatch",
    "post-applypatch",
    "pre-commit",
    "pre-merge-commit",
    "prepare-commit-msg",
    "commit-msg",
    "post-commit",
    "pre-rebase",
    "post-checkout",
    "post-merge",
    "pre-push",
    "pre-receive",
    "update",
    "post-receive",
    "post-update",
    "reference-transaction",
    "push-to-checkout",
    "pre-auto-gc",
    "post-rewrite",
    "post-index-change",
];

/// Programs that note each time they run, by their name: every hook in each repository's hooks
/// folder, one its config defines for every hook (`mark`), and its file system monitor
/// (`fsmonitor`).
struct Marks {
    ran: PathBuf,
}

impl Marks {
    fn install(root: &Path, repos: &[&Repo]) -> Marks {
        let ran = root.join("ran");
        let mark = root.join("mark");
        let script = format!(
            "#!/bin/sh\nbasename \"$0\" >> '{}'\ncat > /dev/null\n",
            ran.display()
        );
        std::fs::write(&mark, script).unwrap();
        std::fs::set_permissions(&mark, std::fs::Permissions::from_mode(0o755)).unwrap();
        for repo in repos {
            let common = git(
                repo.path(),
                &["rev-parse", "--path-format=absolute", "--git-common-dir"],
            );
            let hooks = Path::new(common.trim()).join("hooks");
            std::fs::create_dir_all(&hooks).unwrap();
            for hook in HOOKS {
                std::fs::copy(&mark, hooks.join(hook)).unwrap();
            }
            git(
                repo.path(),
                &["config", "hook.mark.command", mark.to_str().unwrap()],
            );
            for hook in HOOKS {
                git(repo.path(), &["config", "--add", "hook.mark.event", hook]);
            }
            let monitor = root.join("fsmonitor");
            std::fs::copy(&mark, &monitor).unwrap();
            git(
                repo.path(),
                &["config", "core.fsmonitor", monitor.to_str().unwrap()],
            );
        }
        Marks { ran }
    }

    /// Checks that a ref updated in `repo` as the person would update it runs the hook in its
    /// hooks folder and the one its config defines, where their git runs hooks defined in config,
    /// and their `git status` their file system monitor, so that none running in a move says
    /// something.
    fn run_for_the_person(&self, repo: &Repo) {
        std::fs::remove_file(&self.ran).ok();
        assert!(git_as_the_person(
            repo.path(),
            &["update-ref", "refs/koyo/control", "HEAD"]
        ));
        assert!(git_as_the_person(repo.path(), &["status"]));
        let ran = std::fs::read_to_string(&self.ran).unwrap_or_default();
        let defined = defined_in_config(repo).then_some("mark\n");
        let mut each = ["reference-transaction\n", "fsmonitor\n"].into_iter().chain(defined);
        assert!(each.all(|program| ran.contains(program)), "{ran}");
        git(repo.path(), &["update-ref", "-d", "refs/koyo/control"]);
    }

    /// Runs `step` and checks that no hook ran in it.
    fn none_run<T>(&self, step: impl FnOnce() -> T) -> T {
        std::fs::remove_file(&self.ran).ok();
        let done = step();
        let ran = std::fs::read_to_string(&self.ran).unwrap_or_default();
        assert!(ran.is_empty(), "hooks ran: {ran}");
        done
    }
}

/// Whether the person's git in `repo` runs the hook their config defines for a ref's update,
/// as git itself lists the hooks it runs for one: git 2.54 brought hooks defined in config, and
/// the list, which an older git doesn't have and so names none.
fn defined_in_config(repo: &Repo) -> bool {
    let listed = Command::new("git")
        .args(["hook", "list", "reference-transaction"])
        .current_dir(repo.path())
        .output()
        .unwrap();
    String::from_utf8_lossy(&listed.stdout)
        .lines()
        .any(|hook| hook == "mark")
}

#[test]
fn no_program_of_the_persons_runs_in_a_snapshot_a_send_an_arrival_or_a_bring_forward() {
    let hosts = Hosts::new();
    let buildbox = hosts.buildbox();
    let marks = Marks::install(&hosts.root.0, &[&hosts.mini, &buildbox]);
    marks.run_for_the_person(&hosts.mini);

    let sent = marks.none_run(|| hosts.mini.snapshot(&hosts.worktree, "m1", &[]).unwrap());
    marks.none_run(|| hosts.send(&hosts.mini, &buildbox, "m1"));
    let arrival = marks.none_run(|| buildbox.arrive(&sent, BRANCH, &hosts.arriving()).unwrap());
    marks.none_run(|| {
        hosts.mini.park("w1", &sent).unwrap();
        hosts.mini.forget_move("m1").unwrap();
        buildbox.forget_move("m1").unwrap();
    });
    work_on_buildbox(&arrival.path);
    let back = marks.none_run(|| buildbox.snapshot(&arrival.path, "m2", &[]).unwrap());
    marks.none_run(|| hosts.send(&buildbox, &hosts.mini, "m2"));
    marks.none_run(|| {
        hosts
            .mini
            .bring_forward(&hosts.worktree, "w1", BRANCH, BRANCH, &back)
            .unwrap();
    });
}
