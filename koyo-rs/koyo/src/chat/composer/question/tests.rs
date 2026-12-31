use koyo_agent::ids::RequestId;
use koyo_agent::requests::Question;

use super::QuestionDrawer;
use crate::chat::tests::question;

fn asked(text: &str, multi_select: bool) -> Question {
    question(text, multi_select, &["A", "B", "C"])
}

fn drawer(questions: Vec<Question>) -> QuestionDrawer {
    QuestionDrawer::new(RequestId("q".into()), questions)
}

#[test]
fn going_back_shows_what_was_chosen_and_it_can_be_changed() {
    let mut drawer = drawer(vec![asked("one", false), asked("two", false)]);
    assert_eq!(drawer.choose(0), Some(true));
    assert!(drawer.go_on(None));
    assert!(
        drawer.chosen().is_empty(),
        "the next one starts with nothing chosen"
    );

    drawer.show(0);
    assert_eq!(drawer.chosen(), ["A"]);
    assert_eq!(drawer.choose(1), Some(true));
    assert!(drawer.go_on(None));
    assert_eq!(drawer.choose(2), Some(false));
    assert!(drawer.has_any_answer());
    let answers = drawer.submit(None).expect("answers submit once provided");
    assert_eq!(answers["one"], ["B"]);
    assert_eq!(answers["two"], ["C"]);
}

#[test]
fn send_is_disabled_until_answered_and_navigation_preserves_choices() {
    let mut drawer = drawer(vec![asked("one", false), asked("two", true), asked("three", false)]);
    assert!(!drawer.has_any_answer());
    assert!(drawer.submit(None).is_none());
    drawer.show(2);
    assert_eq!(drawer.shown().map(|q| q.id.as_str()), Some("three"));
    assert_eq!(drawer.choose(0), Some(false));
    assert!(drawer.has_any_answer());
    drawer.show(0);
    assert_eq!(drawer.choose(1), Some(true));
    drawer.show(2);
    assert_eq!(drawer.chosen(), ["A"]);
    let answers = drawer.submit(None).expect("submits answered questions");
    assert_eq!(answers["one"], ["B"]);
    assert_eq!(answers["three"], ["A"]);
}

#[test]
fn words_stand_for_a_single_choice_and_join_several() {
    let mut one = drawer(vec![asked("one", false)]);
    one.choose(0);
    assert!(one.go_on(Some("mine".into())));
    assert_eq!(one.answers["one"], ["mine"]);

    let mut several = drawer(vec![asked("one", true)]);
    several.choose(0);
    several.choose(1);
    assert!(several.go_on(Some("mine".into())));
    assert_eq!(several.answers["one"], ["A", "B", "mine"]);
}

#[test]
fn an_answer_that_did_not_go_shows_the_last_again_as_it_was() {
    let mut drawer = drawer(vec![asked("one", false), asked("two", true)]);
    drawer.choose(0);
    assert!(drawer.go_on(None));
    drawer.choose(1);
    assert!(drawer.go_on(None));
    assert!(drawer.shown().is_none());

    drawer.not_finished();

    assert_eq!(drawer.shown().map(|shown| shown.id.as_str()), Some("two"));
    assert_eq!(drawer.chosen(), ["B"]);
}

#[test]
fn a_preview_is_of_what_is_pointed_at_then_chosen_then_the_first() {
    let mut with_previews = asked("one", false);
    with_previews.options[0].preview = Some("a".into());
    with_previews.options[2].preview = Some("c".into());
    let mut drawer = drawer(vec![with_previews]);

    assert_eq!(drawer.previewed(), Some(0));
    drawer.choose(2);
    assert_eq!(drawer.previewed(), Some(2));
    drawer.pointing_at = Some(1);
    assert_eq!(drawer.previewed(), None, "that one has none");
    drawer.pointing_at = Some(0);
    assert_eq!(drawer.previewed(), Some(0));
}
