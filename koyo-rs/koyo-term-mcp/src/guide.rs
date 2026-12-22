//! The MCP `instructions`, what an agent is told of the server as it connects: only what no one
//! tool's description can say, as they're sent to every agent whatever it goes on to do. With
//! the app, or on a host with none, the terminals' alone; what a server doesn't list, no word
//! here names.

use crate::server::Lists;

/// The MCP `instructions` where the app's tools are listed.
const INSTRUCTIONS: &str = "\
Koyo is the app the person works in; these tools act in its window as they would. Never edit \
its settings or data files yourself. app_status says what the window shows, project_list the \
projects and worktrees, tab_list the panes and their ids.

What you open works without being shown. Pass `select: true` only when the person asked to see \
it: it switches their window.

The person comes first. `person_has_control` means they're using that terminal, page, desktop or \
device: don't take it back or wait for it, work in another of your own.

A failure is `{ code, message, retryable }`: the message says what to do, and only a retryable \
one is worth repeating. A call sent twice with one `requestId` acts once.";

/// The MCP `instructions` on a host with no app, where only the terminals are served.
const TERMINAL_INSTRUCTIONS: &str = "\
Koyo is the app the person works in; these tools open and drive the terminals of the worktree \
you run in, which they see on their own devices.

The person comes first. `person_has_control` means they're using that terminal: don't take it \
back or wait for it, open another.

A failure is `{ code, message, retryable }`: the message says what to do, and only a retryable \
one is worth repeating. A call sent twice with one `requestId` acts once.";

/// The instructions for a server that reaches the app as `app` lists it, or with none.
pub fn instructions(app: Option<Lists>) -> &'static str {
    match app {
        Some(Lists::Every | Lists::OnAServer) => INSTRUCTIONS,
        None => TERMINAL_INSTRUCTIONS,
    }
}

#[cfg(test)]
mod tests {
    use koyo_term_control::catalog::Scope;

    use super::*;

    /// They're sent on every connection, so they stay short, and a tool they name is one the
    /// server lists.
    #[test]
    fn the_instructions_are_short_and_name_only_tools_listed() {
        for lists in [Some(Lists::Every), Some(Lists::OnAServer), None] {
            let said = instructions(lists);
            assert!(said.split_whitespace().count() <= 150, "{lists:?}");
            let listed = crate::tools::list(&Scope::AGENT, lists.map(|lists| (lists, true)));
            let named = said.split(|c: char| !(c.is_ascii_lowercase() || c == '_'));
            let domains = ["app_", "project_", "worktree_", "tab_", "pane_", "terminal_"];
            for name in named.filter(|word| domains.iter().any(|domain| word.starts_with(domain))) {
                assert!(listed.iter().any(|tool| tool.name == name), "{lists:?} has no {name}");
            }
        }
    }
}
