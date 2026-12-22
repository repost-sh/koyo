use super::*;

fn agent(id: &str) -> Actor {
    Actor {
        id: id.into(),
        label: id.to_uppercase(),
    }
}

#[test]
fn an_agent_claims_a_free_page_and_never_another_agents() {
    let mut control = Control::default();
    assert_eq!(control.agent_claims(agent("a"), None), Ok(()));
    assert_eq!(control.agent(), Some(&agent("a")));
    assert_eq!(
        control.agent_claims(agent("b"), None),
        Err(Refused::ControlRequired { holder: agent("a") })
    );
    assert_eq!(control.agent_claims(agent("a"), None), Ok(()), "renewed");
    control.agent_releases(&agent("b"));
    assert_eq!(control.agent(), Some(&agent("a")), "not its lease to end");
    control.agent_releases(&agent("a"));
    assert_eq!(control.holder, None);
    assert_eq!(control.agent_claims(agent("b"), None), Ok(()));
}

/// The agent desktop and a device are shared: whichever agent acts has its turn, never over the
/// person.
#[test]
fn agents_take_turns_on_what_they_share_and_the_person_comes_first() {
    let mut control = Control::default();
    for name in ["a", "b", "a"] {
        assert_eq!(control.agent_takes_turn(agent(name)), Ok(()));
        assert_eq!(control.agent(), Some(&agent(name)));
    }
    control.person_takes();
    assert!(control.agent_takes_turn(agent("b")).is_err());
}

#[test]
fn the_person_using_a_page_an_agent_holds_changes_nothing_and_take_control_takes_it() {
    let mut control = Control::default();
    control.agent_claims(agent("a"), None).ok();
    assert!(!control.person_uses(), "a press or key by mistake");
    assert_eq!(control.agent(), Some(&agent("a")));
    assert_eq!(control.displaced, None);
    assert_eq!(control.person_takes(), Some(agent("a")));
    assert!(control.person_holds());
    assert!(!control.person_using(), "theirs to keep");
    assert_eq!(control.displaced, Some(agent("a")));
    assert!(control.person_uses());
    assert!(!control.person_using(), "using it doesn't make it a page they're only using");
    assert!(matches!(
        control.agent_claims(agent("a"), None),
        Err(Refused::PersonHasControl { mode: Mode::Explicit, .. })
    ));
    control.person_gives_back();
    assert_eq!(control.holder, None);
    assert_eq!(control.displaced, None);
    assert_eq!(control.agent_claims(agent("b"), None), Ok(()));
}

#[test]
fn a_lease_taken_again_after_the_person_had_the_page_is_another() {
    let mut control = Control::default();
    control.agent_claims(agent("a"), None).unwrap();
    let first = control.agent_lease().map(|(_, lease)| lease);
    control.agent_claims(agent("a"), None).unwrap();
    assert_eq!(control.agent_lease().map(|(_, lease)| lease), first, "renewed");
    control.person_takes();
    control.person_gives_back();
    assert_eq!(control.agent_lease(), None);
    control.agent_claims(agent("a"), None).unwrap();
    let again = control.agent_lease().map(|(_, lease)| lease);
    assert_ne!(again, first, "taken again, it's another lease");
}

#[test]
fn a_page_nobody_held_is_the_persons_once_they_use_it() {
    let mut control = Control::default();
    assert!(control.person_uses());
    assert!(control.person_holds());
    assert!(control.person_using());
    assert_eq!(control.displaced, None, "nobody to name");
    assert!(control.agent_claims(agent("a"), None).is_err());
}
