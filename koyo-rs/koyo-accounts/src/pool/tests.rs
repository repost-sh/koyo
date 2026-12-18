//! The pool's accounts as the records a device follows: an account named by its email with its
//! token, its reading, and the account in use, which is what a process started now is given.

#![expect(
    clippy::float_cmp,
    reason = "the times compared are the ones given, carried through unchanged"
)]

use std::collections::BTreeSet;

use super::*;

fn email(typed: &str) -> Email {
    Email::new(typed).unwrap()
}

fn token(secret: &str) -> SetupToken {
    SetupToken::new(secret, 1_800_000_000.).unwrap()
}

/// A reading heard at `measured_at` of a week `used`, resetting a day later.
fn reading(measured_at: f64, used: f64) -> PoolUsage {
    PoolUsage {
        measured_at,
        five_hour: None,
        seven_day: Some(Window {
            utilization: used,
            resets_at: measured_at + 86_400.,
        }),
        scopes: Vec::new(),
    }
}

/// `pool` after it heard `write`.
fn heard(pool: &mut PoolView, write: &Write) {
    pool.take(&write.key, write.value.as_deref());
}

#[test]
fn an_account_is_the_email_typed_trimmed_in_lower_case_and_names_its_records() {
    let ana = email("  Ana@Example.com \n");
    assert_eq!(ana.as_str(), "ana@example.com");
    assert_eq!(Email::named("ana@example.com"), Some(ana.clone()));
    assert_eq!(Email::named("Ana@example.com"), None);
    assert_eq!(Email::new(" "), Err(EmailRefused::Empty));
    for typed in ["ana", "ana@", "@example.com", "ana@example", "ana@example.c", "a/b@example.com"] {
        assert_eq!(Email::new(typed), Err(EmailRefused::NotAnEmail), "{typed}");
    }
    let long = format!("{}@example.com", "a".repeat(1024));
    assert_eq!(Email::new(&long), Err(EmailRefused::NotAnEmail));
    let write = Write::account(&ana, Some(&token("sk-ant-oat01-ana")));
    assert_eq!(write.key.to_string(), "account/ana@example.com");
    assert_eq!(Write::usage(&ana, None).key.to_string(), "usage/ana@example.com");
}

#[test]
fn a_token_is_what_setup_token_prints_whatever_whitespace_the_paste_carries_and_is_never_shown() {
    let pasted = SetupToken::new("\t sk-ant-oat01-AbC_d   \r\n -9 \n", 1_800_000_000.).unwrap();
    assert_eq!(pasted.secret(), "sk-ant-oat01-AbC_d-9");
    assert_eq!(pasted.expires_at(), 1_800_000_000. + 365. * 86_400.);
    assert!(!format!("{pasted:?}").contains("sk-ant"));
    assert_eq!(SetupToken::new(" ", 0.), Err(TokenRefused::Empty));
    for pasted in [
        "sk-ant-api03-key",
        "sk-ant-ort01-refresh",
        "sk-ant-oat01-one.two",
        "hello",
    ] {
        assert_eq!(
            SetupToken::new(pasted, 0.),
            Err(TokenRefused::NotAToken),
            "{pasted}"
        );
    }
    assert_eq!(SetupToken::decode(&pasted.encode()), Some(pasted.clone()));
    let write = Write::account(&email("ana@example.com"), Some(&pasted));
    assert!(!format!("{write:?}").contains("sk-ant"));
}

#[test]
fn what_a_process_is_given_is_the_account_in_use_with_its_token_while_the_pool_has_it() {
    let mut pool = PoolView::default();
    let (ana, bob) = (email("ana@example.com"), email("bob@example.com"));
    let given = |pool: &PoolView| {
        pool.given()
            .map(|(email, token)| (email.as_str().to_owned(), token.secret().to_owned()))
    };
    heard(&mut pool, &Write::account(&ana, Some(&token("sk-ant-oat01-ana"))));
    heard(&mut pool, &Write::account(&bob, Some(&token("sk-ant-oat01-bob"))));
    assert_eq!(given(&pool), None, "none in use");

    heard(&mut pool, &Write::in_use(Some(&bob)));
    assert_eq!(pool.in_use, Some(bob.clone()));
    let bobs = Some(("bob@example.com".to_owned(), "sk-ant-oat01-bob".to_owned()));
    assert_eq!(given(&pool), bobs);

    heard(&mut pool, &Write::account(&bob, Some(&token("sk-ant-oat01-bob-2"))));
    let replaced = Some(("bob@example.com".to_owned(), "sk-ant-oat01-bob-2".to_owned()));
    assert_eq!(given(&pool), replaced, "a token replaced is the one given");

    heard(&mut pool, &Write::account(&bob, None));
    assert_eq!(given(&pool), None, "the account in use removed");
    heard(&mut pool, &Write::in_use(None));
    assert_eq!(pool.in_use, None);
}

#[test]
fn a_reading_is_kept_by_its_account_and_a_record_koyo_didnt_write_says_nothing() {
    let mut pool = PoolView::default();
    let ana = email("ana@example.com");
    let usage = reading(1_800_000_000., 0.41);
    heard(&mut pool, &Write::usage(&ana, Some(&usage)));
    assert_eq!(pool.usage.get(&ana), Some(&usage));
    heard(&mut pool, &Write::usage(&ana, None));
    assert!(pool.usage.is_empty());

    let mut odd = Write::account(&ana, Some(&token("sk-ant-oat01-ana")));
    odd.key.name = "Ana@example.com/".parse().unwrap();
    heard(&mut pool, &odd);
    let unread = Write {
        value: Some(b"not json".to_vec()),
        ..Write::account(&ana, None)
    };
    heard(&mut pool, &unread);
    let elsewhere = Write {
        value: Some(b"someone".to_vec()),
        ..Write::in_use(None)
    };
    heard(&mut pool, &elsewhere);
    assert_eq!(pool, PoolView::default());
}

#[test]
fn a_later_reading_says_more_when_a_window_moved_or_the_last_one_has_stood_two_minutes() {
    let last = reading(1_800_000_000., 0.40);
    let later = |after: f64, used: f64| PoolUsage {
        seven_day: last.seven_day.map(|week| Window {
            utilization: used,
            ..week
        }),
        ..reading(1_800_000_000. + after, used)
    };
    assert!(!later(30., 0.405).says_more_than(&last), "half a point");
    assert!(later(30., 0.415).says_more_than(&last), "a point and a half");
    assert!(later(120., 0.40).says_more_than(&last), "unmoved, two minutes on");
    let reset = PoolUsage {
        measured_at: 1_800_000_030.,
        ..reading(1_800_000_000. + 604_800., 0.40)
    };
    assert!(reset.says_more_than(&last), "its reset moved");
    let five_hours = PoolUsage {
        five_hour: last.seven_day,
        ..later(30., 0.40)
    };
    assert!(five_hours.says_more_than(&last), "a window came");
    assert!(later(30., 0.40).says_more_than(&five_hours), "a window went");
}

#[test]
fn a_reading_knows_the_models_the_last_knew_of_its_scopes_and_one_newly_named_says_more() {
    let scope = |used: f64, models: &[&str]| Scope {
        id: "264d05e766ec".into(),
        window: Window {
            utilization: used,
            resets_at: 1_800_604_800.,
        },
        models: models.iter().map(|&model| model.to_owned()).collect(),
    };
    let last = PoolUsage {
        scopes: vec![scope(0.57, &["Fable 5.2"])],
        ..reading(1_800_000_000., 0.40)
    };
    let heard = |used: f64, models: &[&str]| PoolUsage {
        measured_at: 1_800_000_030.,
        scopes: vec![scope(used, models)],
        ..last.clone()
    };
    let unnamed = heard(0.57, &[]).knowing(Some(&last));
    assert_eq!(unnamed.scopes, last.scopes, "a name once learned stays");
    assert!(!unnamed.says_more_than(&last));
    let named = heard(0.57, &["Opus 5.5"]).knowing(Some(&last));
    let both = BTreeSet::from(["Fable 5.2".to_owned(), "Opus 5.5".to_owned()]);
    assert_eq!(named.scopes[0].models, both);
    assert!(named.says_more_than(&last), "a model newly named");
    assert!(heard(0.59, &[]).knowing(Some(&last)).says_more_than(&last), "its use moved");
    let none = PoolUsage {
        scopes: Vec::new(),
        ..last.clone()
    };
    assert!(last.says_more_than(&none), "a scope came");
    assert!(none.says_more_than(&last), "a scope went");
}
