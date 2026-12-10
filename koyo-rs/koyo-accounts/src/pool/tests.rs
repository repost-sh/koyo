//! The pool's accounts as the records a device follows: an account named by its email with its
//! token, its reading, and the account in use, which is what a process started now is given.

#![expect(
    clippy::float_cmp,
    reason = "the times compared are the ones given, carried through unchanged"
)]

use serde_json::json;

use super::*;

fn email(typed: &str) -> Email {
    Email::new(typed).unwrap()
}

fn token(secret: &str) -> SetupToken {
    SetupToken::new(secret, 1_800_000_000.).unwrap()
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
fn a_token_is_what_setup_token_prints_and_is_never_shown() {
    let pasted = SetupToken::new("  sk-ant-oat01-AbC_d-9 \n", 1_800_000_000.).unwrap();
    assert_eq!(pasted.secret(), "sk-ant-oat01-AbC_d-9");
    assert_eq!(pasted.expires_at(), 1_800_000_000. + 365. * 86_400.);
    assert!(!format!("{pasted:?}").contains("sk-ant"));
    assert_eq!(SetupToken::new(" ", 0.), Err(TokenRefused::Empty));
    for pasted in [
        "sk-ant-api03-key",
        "sk-ant-ort01-refresh",
        "sk-ant-oat01 two",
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
    let usage = PoolUsage {
        measured_at: 1_800_000_000.,
        usage: json!({"seven_day": {"pct": 41.0}}).as_object().unwrap().clone(),
    };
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
