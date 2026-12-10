//! Pairing a server with this Mac's Claude accounts, on a sandbox keeping ana and bob, the pool's
//! gateway standing in as the accounts' tests have it: the dialog through both, the token shown
//! as dots, one that isn't a token refused, ana paired, bob skipped, and the dialog closed after
//! him; the server then paired with ana alone.

use gpui_kit::{AppContext as _, TestAppContext, VisualTestContext, px, size};
use koyo_accounts::pool::token_name;
use koyo_gateway_control::DeviceId;
use koyo_gateway_control::kinds::CLAUDE_TOKEN;

use super::{Leave, Pairing, open, unpaired};
use crate::accounts::tests::pool::{given_back, key, pool_on};
use crate::accounts::tests::{USAGE, on, two_kept, usage};
use crate::modal;
use crate::test_support::{Blank, in_window};

#[gpui_kit::test]
fn pairing_goes_through_the_macs_accounts_pairing_one_and_skipping_the_other(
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

    let (parent, _) = in_window(size(px(900.), px(700.)), cx, |_, cx| cx.new(|_| Blank));
    let vmi = (server, "vmi3823688".to_owned());
    (cx.update_window(parent, |_, window, cx| open(vmi, asked, Leave::Skip, window, cx))).unwrap();
    cx.run_until_parked();
    let over = cx.read(modal::window).expect("the dialog");
    let dialog = cx.read(modal::current::<Pairing>).expect("pairing");
    let cx = &mut VisualTestContext::from_window(over, cx);
    let type_and_pair = |typed: &str, cx: &mut VisualTestContext| {
        cx.update(|window, cx| {
            dialog.update(cx, |pairing, cx| {
                pairing.input.update(cx, |input, cx| input.set_value(typed.to_owned(), window, cx));
                pairing.pair(window, cx);
            });
        });
        cx.run_until_parked();
    };
    let asking = |cx: &mut VisualTestContext| {
        cx.read(|cx| (dialog.read(cx).accounts.first().cloned(), dialog.read(cx).refused.clone()))
    };
    assert!(cx.read(|cx| dialog.read(cx).input.read(cx).presentation().is_masked()));
    assert_eq!(asking(cx), (Some(ana.clone()), None));

    type_and_pair("hello", cx);
    let refused = "That isn't a token claude setup-token prints: those start with sk-ant-oat.";
    assert_eq!(asking(cx), (Some(ana.clone()), Some(refused.into())));

    type_and_pair(" sk-ant-oat01-stand-in_FOR-tests \n", cx);
    assert_eq!(asking(cx), (Some(bob.clone()), None));
    let value = cx.read(|cx| dialog.read(cx).input.read(cx).value().to_string());
    assert_eq!(value, "", "bob's asked for with an empty field");

    cx.update(|window, cx| dialog.update(cx, |pairing, cx| pairing.next(window, cx)));
    cx.run_until_parked();
    assert!(cx.read(modal::current::<Pairing>).is_none(), "closed after bob");

    let paired = given_back(&accounts, &gateway, cx);
    let names: Vec<_> = (paired.iter())
        .filter(|write| write.key.kind == CLAUDE_TOKEN)
        .map(|write| write.key.name.as_str().to_owned())
        .collect();
    assert_eq!(names, [token_name(&server.to_string(), &ana)]);
    assert_eq!(cx.read(|cx| unpaired(server, cx)), [bob]);
}
