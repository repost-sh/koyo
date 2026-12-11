//! What deleting a worktree does to its copies parked on the pool's other hosts
//! (`docs/hosts.md` 6.5), as the host it's on answers `worktrees.copies`: those copies go too,
//! and a host that's offline loses its copy when it's back.

use gpui_kit::App;
use koyo_gateway_control::DeviceId;
use koyo_workspace_control::Copies;
use koyo_workspace_control::words::Named;

use crate::hosts::Hosts;
use crate::shell::moves::named;

/// What the dialog says of the worktree's parked copies: "Its copies on this Mac and mini go
/// too.", and "mini is offline. Its copy goes when it's back."
pub(super) fn lines(copies: &Copies, cx: &App) -> Vec<String> {
    let mut lines = Vec::new();
    let parked = names(&copies.parked, cx);
    match parked.as_slice() {
        [] => {}
        [_] => lines.push(format!("Its copy on {} goes too.", listed(&parked, false))),
        _ => lines.push(format!("Its copies on {} go too.", listed(&parked, false))),
    }
    let owed = names(&copies.owed, cx);
    match owed.as_slice() {
        [] => {}
        [_] => lines.push(format!(
            "{} is offline. Its copy goes when it's back.",
            listed(&owed, true)
        )),
        _ => lines.push(format!(
            "{} are offline. Their copies go when they're back.",
            listed(&owed, true)
        )),
    }
    lines
}

/// The hosts the pool knows by `keys`, as the person calls them.
fn names(keys: &[DeviceId], cx: &App) -> Vec<Named> {
    let hosts = Hosts::global(cx);
    (keys.iter())
        .map(|key| named(&hosts.id_of(*key), cx))
        .collect()
}

/// `names` one after the other, the last after "and", at a sentence's start when `starting`:
/// "this Mac, mini and buildbox".
fn listed(names: &[Named], starting: bool) -> String {
    let said: Vec<&str> = (names.iter().enumerate())
        .map(|(at, name)| match at {
            0 if starting => name.starting.as_str(),
            _ => name.within.as_str(),
        })
        .collect();
    match said.split_last() {
        Some((last, [])) => (*last).to_owned(),
        Some((last, rest)) => format!("{} and {last}", rest.join(", ")),
        None => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::TestAppContext;
    use koyo_gateway_control::DeviceId;
    use koyo_workspace_control::Copies;

    use super::lines;
    use crate::hosts::{self, Member, Pool};
    use crate::test_support::init;

    #[gpui_kit::test]
    fn the_copies_parked_elsewhere_go_too_and_an_offline_host_loses_its_copy_when_back(
        cx: &mut TestAppContext,
    ) {
        let key = |byte| DeviceId::from_bytes([byte; 32]);
        let (this, mini, buildbox) = (key(1), key(2), key(3));
        cx.update(|cx| {
            init(cx);
            let members = vec![
                Member::unreachable(mini, "mini"),
                Member::unreachable(buildbox, "buildbox"),
            ];
            hosts::follow_pool(cx, Some(Pool::On { this: (this, "Mac".to_owned()), members }));
        });
        let said = |copies: Copies| cx.read(|cx| lines(&copies, cx));

        let none = Copies {
            parked: Vec::new(),
            owed: Vec::new(),
        };
        assert!(said(none).is_empty());
        let both = Copies {
            parked: vec![this, mini],
            owed: vec![buildbox],
        };
        assert_eq!(
            said(both),
            [
                "Its copies on this Mac and mini go too.",
                "buildbox is offline. Its copy goes when it's back.",
            ]
        );
        let one = Copies {
            parked: vec![buildbox],
            owed: vec![mini, buildbox],
        };
        assert_eq!(
            said(one),
            [
                "Its copy on buildbox goes too.",
                "mini and buildbox are offline. Their copies go when they're back.",
            ]
        );
    }
}
