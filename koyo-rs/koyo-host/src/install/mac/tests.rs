//! A Mac's install, in a scratch folder: a program in a bundle runs through `current`, a build is
//! cloned in place once and again only when another build of its commit replaces it, and a
//! version is removed once no process runs from it.

use std::process::Command;

use super::*;

use super::super::tests::scratch::scratch;

/// A bundle `Some.app` in `root`, its program `koyo` holding `text`.
fn bundle(root: &Path, text: &str) -> PathBuf {
    let bundle = root.join("Some.app");
    fs::create_dir_all(bundle.join("Contents/MacOS")).unwrap();
    fs::write(bundle.join("Contents/MacOS/koyo"), text).unwrap();
    bundle
}

#[test]
fn a_program_in_a_bundle_runs_through_current_and_one_outside_keeps_its_path() {
    let root = Root::at("/data/install");
    let program = Path::new("/Applications/Koyo Dev.app/Contents/MacOS/koyo-agent-host");
    assert_eq!(
        through_current(program, &root),
        Some(PathBuf::from("/data/install/current/Koyo.app/Contents/MacOS/koyo-agent-host"))
    );
    assert_eq!(through_current(Path::new("/checkout/target/debug/koyo"), &root), None);
    assert_eq!(through_current(Path::new("/x/Contents/MacOS/koyo"), &root), None);
}

#[test]
fn a_build_is_cloned_once_and_again_only_for_another_build_of_its_commit() {
    let path = scratch("mac-install-put");
    let root = Root::at(path.join("install"));
    let first = bundle(&path, "first");
    let may = Blocking::lent();

    put(&root, "0.1.0-abc", &first, may).unwrap();
    flip(&root, "0.1.0-abc", may).unwrap();
    let running = root.current().join("Koyo.app/Contents/MacOS/koyo");
    assert_eq!(fs::read_to_string(&running).unwrap(), "first");
    let installed = fs::canonicalize(root.version("0.1.0-abc")).unwrap();
    put(&root, "0.1.0-abc", &first, may).unwrap();
    assert_eq!(fs::read_dir(root.versions()).unwrap().count(), 1, "the same build isn't cloned again");
    put(&root, "0.1.0-abc", &installed.join("Koyo.app"), may).unwrap();
    assert_eq!(fs::read_dir(root.versions()).unwrap().count(), 1, "running from the install keeps it");

    fs::write(first.join("Contents/MacOS/koyo"), "rebuilt").unwrap();
    put(&root, "0.1.0-abc", &first, may).unwrap();
    assert_eq!(fs::read_to_string(&running).unwrap(), "rebuilt");
    prune(&root, "0.1.0-abc", may).unwrap();
    let left: Vec<_> = fs::read_dir(root.versions()).unwrap().map(|entry| entry.unwrap().file_name()).collect();
    assert_eq!(left, ["0.1.0-abc"], "the build it replaced goes once nothing runs from it");
    fs::remove_dir_all(&path).unwrap();
}

#[test]
fn a_version_a_process_runs_from_is_kept_until_it_ends() {
    let path = scratch("mac-install-prune");
    let root = Root::at(path.join("install"));
    let may = Blocking::lent();
    let old = root.version("0.1.0-old").join("Koyo.app/Contents/MacOS");
    fs::create_dir_all(&old).unwrap();
    fs::copy("/bin/sleep", old.join("sleep")).unwrap();
    fs::create_dir_all(root.version("0.1.0-new")).unwrap();
    let mut running = Command::new(old.join("sleep")).arg("30").spawn().unwrap();

    prune(&root, "0.1.0-new", may).unwrap();
    assert!(root.version("0.1.0-old").is_dir(), "a process runs from it");
    running.kill().unwrap();
    running.wait().unwrap();
    prune(&root, "0.1.0-new", may).unwrap();
    assert!(!root.version("0.1.0-old").exists());
    assert!(root.version("0.1.0-new").is_dir());
    fs::remove_dir_all(&path).unwrap();
}
