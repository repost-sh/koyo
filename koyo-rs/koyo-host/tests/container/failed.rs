//! What the command can't run: a folder outside the work folder, or words it doesn't take. It
//! ends with 125 and says why, and asks Incus for nothing.

use super::{Test, piped, ran, web};

pub(super) const TESTS: &[Test] = &[(
    "failed::a_folder_outside_the_work_folder_or_a_word_amiss_ends_125_saying_why",
    a_folder_outside_the_work_folder_or_a_word_amiss_ends_125_saying_why,
)];

fn a_folder_outside_the_work_folder_or_a_word_amiss_ends_125_saying_why() {
    let web = web("container-failed");
    let made = web.standin.requests().len();
    let outside = format!("{}/web", web.layout.home);
    let words = ["exec", "--cwd", &outside, "--", "/bin/sh", "-c", "echo ran"];
    let (out, err, status) = ran(piped(&web, &words, &[]), "");
    assert_eq!(out, "");
    assert_eq!(err, format!("koyo container exec: {outside} isn't in a worktree's container\n"));
    assert_eq!(status.code(), Some(125));

    let words = ["exec", "--cwd", &web.checkout, "/bin/sh", "-c", "echo ran"];
    let (out, err, status) = ran(piped(&web, &words, &[]), "");
    assert_eq!(out, "");
    assert!(err.starts_with("usage: koyo container exec [--incus <socket>]"), "{err}");
    assert_eq!(status.code(), Some(125));
    assert_eq!(web.standin.requests().len(), made);
}
