//! The ignored files a first arrival offers to bring along (`docs/hosts.md` 4.4).

use koyo_git::{OfferedFile, Place, offered_files};

use super::*;

#[test]
fn a_first_arrival_offers_small_env_files_outside_ignored_folders() {
    let root = Scratch(common::scratch("offered"));
    let app = &root.0;
    git(app, &["init", "--quiet", "-b", "main"]);
    write(
        app,
        ".gitignore",
        "node_modules/\n.env*\n.envrc\n.dev.vars\n*.secret\n",
    );
    write(app, ".env.example", "A=\n");
    git(app, &["add", "--all", "--force"]);
    git(app, &["commit", "--quiet", "-m", "base"]);
    for (file, text) in [
        (".env", "A=1\n"),
        (".env.local", "B=2\n"),
        (".dev.vars", "C=3\n"),
        ("app/.envrc", "export D=4\n"),
        ("node_modules/pkg/.env", "E=5\n"),
        ("notes.secret", "F=6\n"),
    ] {
        write(app, file, text);
    }
    let megabyte = "x".repeat(1024 * 1024);
    write(app, ".env.edge", &megabyte);
    write(app, ".env.big", &format!("{megabyte}x"));

    let offered = |path: &str, size: u64| OfferedFile {
        path: path.into(),
        size,
    };
    assert_eq!(
        offered_files(&Place::Here, app).unwrap(),
        [
            offered(".dev.vars", 4),
            offered(".env", 4),
            offered(".env.edge", 1024 * 1024),
            offered(".env.local", 4),
            offered("app/.envrc", 11),
        ]
    );

    for n in 0..200 {
        write(app, &format!("many/.env.{n}"), "G=7\n");
    }
    let offered = offered_files(&Place::Here, app).unwrap();
    assert_eq!(offered.len(), 200);
    assert_eq!(offered[4].path, "app/.envrc");
}
