//! A container's checkout is where its layout puts it: nothing written on the container's disk
//! moves a terminal of its worktree out of it.

use super::moved::{ran, wait_for};
use super::*;

/// A container's agent that sets its checkout's `.git` aside and writes one in the work folder,
/// or in a folder above that, as `/` is on a server, gets no terminal of its worktree run outside
/// its container: the person's app, opening a terminal of `web` by its folder with a command, as
/// a tab of `web` opens one, starts it through `koyo container exec` in `web`, a terminal of
/// `web`'s worktree, and nothing runs on the server.
#[test]
fn a_git_written_above_a_containers_worktree_moves_none_of_its_terminals_out() {
    for (case, above) in [("work", 1), ("root", 2)] {
        let server = server(&format!("termd-planted-{case}"));
        let planted = server.web.ancestors().nth(above).unwrap().to_path_buf();
        fs::rename(server.web.join(".git"), server.web.join(".git-aside")).unwrap();
        fs::create_dir_all(planted.join(".git")).unwrap();
        fs::write(planted.join(".git/HEAD"), "ref: refs/heads/out\n").unwrap();
        let here = planted.join("ran-on-the-server");
        let line = format!("touch '{}'; exec /bin/sleep 60", here.display());
        let person = person(&server);
        let before = ran(&server).len();
        let request = OpenRequest {
            size: Some(Size::cells(60, 12)),
            ..OpenRequest::new(of(Selector::Path(server.web.clone())), Naming::Exactly("tab".into()), Program::Line(line))
        };
        let terminal = person.open(&request).unwrap();
        wait_for(|| ran(&server).len() > before || here.exists());
        let worktree = terminal.worktree.as_ref().map(|worktree| worktree.path.clone());
        let started = ran(&server);
        assert!(
            started.len() > before,
            "{case}: the command started outside `koyo container exec`: {} written; the terminal's worktree {worktree:?}, its place's folder {}",
            here.display(),
            terminal.runs_in.display(),
        );
        let web = format!("--cwd {} --", server.web.display());
        assert!(started[before].contains(&web), "{case}: started as {}", started[before]);
        assert_eq!((worktree, &terminal.runs_in), (Some(server.web.clone()), &server.web), "{case}");
    }
}
