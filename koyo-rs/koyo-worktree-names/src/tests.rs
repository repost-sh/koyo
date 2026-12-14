use super::*;

#[test]
fn slugs_are_lowercase_and_dashed() {
    assert_eq!(slugify("Fix Payout Retries!"), "fix-payout-retries");
    assert_eq!(slugify("  feat/new  thing  "), "feat-new-thing");
    assert_eq!(slugify("v1.2_rc"), "v1.2_rc");
    assert_eq!(slugify("Ünïcode ok"), "ünïcode-ok");
}

#[test]
fn slugs_avoid_what_git_refuses() {
    assert_eq!(slugify("a..b"), "a.b");
    assert_eq!(slugify(".hidden-"), "hidden");
    assert_eq!(slugify("config.lock"), "config");
    assert_eq!(slugify("x.lock.lock"), "x");
    assert_eq!(slugify("!!!"), "");
}

#[test]
fn an_unnamed_existing_branch_names_its_folder_after_itself() {
    let start = Start::Existing {
        branch: "me/Fix-Retries",
    };
    assert_eq!(slug(" ", start), "fix-retries");
    assert_eq!(branch(" ", start), "me/Fix-Retries");
}

#[test]
fn a_new_branch_goes_under_its_prefix() {
    let start = Start::NewBranch { prefix: Some("me") };
    assert_eq!(branch("Fix Retries", start), "me/fix-retries");
    assert_eq!(prefixed(None, "fix-retries"), "fix-retries");
}
