//! Pairing a server with this Mac's Claude accounts, on a sandbox keeping ana and bob, the pool's
//! gateway standing in as the accounts' tests have it: a field for each account the server isn't
//! paired with, each refusing what isn't a token, and pairing the server with its account by
//! one; then only bob asked for.

use gpui_kit::TestAppContext;
use koyo_accounts::pool::token_name;
use koyo_gateway_control::DeviceId;
use koyo_gateway_control::kinds::CLAUDE_TOKEN;

use super::{fields, unpaired};
use crate::accounts::tests::pool::{given_back, key, pool_on};
use crate::accounts::tests::{USAGE, on, two_kept, usage};

#[gpui_kit::test]
fn each_account_a_server_isnt_paired_with_is_asked_for_and_paired_by_its_token(
    cx: &mut TestAppContext,
) {
    let sandbox = two_kept();
    sandbox.http.queue_json(USAGE, 200, &usage(41.));
    let accounts = on(&sandbox, cx);
    let gateway = pool_on(&accounts, cx);
    given_back(&accounts, &gateway, cx);
    let server = DeviceId::from_bytes([7; 32]);
    let (ana, bob) = (key("ana@example.com"), key("bob@example.com"));
    let asked = cx.read(|cx| unpaired(server, cx));
    assert_eq!(asked, [ana.clone(), bob.clone()]);

    let fields = fields(server, "vmi3823688", asked);
    let said: Vec<_> = (fields.iter()).map(|field| (field.title.to_string(), field.secret)).collect();
    assert_eq!(
        said,
        [
            ("Pair ana@example.com with vmi3823688".to_owned(), true),
            ("Pair bob@example.com with vmi3823688".to_owned(), true),
        ]
    );
    let refused = cx.update(|cx| (fields[0].save)("hello", cx));
    assert_eq!(
        refused.unwrap_err().as_ref(),
        "That isn't a token claude setup-token prints: those start with sk-ant-oat."
    );
    cx.update(|cx| (fields[0].save)("sk-ant-oat01-stand-in_FOR-tests", cx)).unwrap();
    cx.run_until_parked();

    let paired = given_back(&accounts, &gateway, cx);
    let names: Vec<_> = (paired.iter())
        .filter(|write| write.key.kind == CLAUDE_TOKEN)
        .map(|write| write.key.name.as_str().to_owned())
        .collect();
    assert_eq!(names, [token_name(server, &ana)]);
    assert_eq!(cx.read(|cx| unpaired(server, cx)), [bob]);
}
