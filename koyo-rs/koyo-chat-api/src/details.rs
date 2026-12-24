//! What an item of work gave back, under its line (`docs/chat.md` 5.3): whether it has anything
//! to show there, an MCP tool's call, and the few lines of what a tool printed that show until
//! it's opened. The Mac's timeline and the phone's core go by these, so a step opens and shows
//! alike on both.

use serde::{Deserialize, Serialize};

use crate::model::{Attachment, Hunk, Item, ItemBody, Tool, ToolFamily};
use crate::words::more_lines;

/// How many lines of what a tool printed show of it until it's opened.
pub const PREVIEW_LINES: usize = 4;

/// A few lines of what a tool printed, as they show until it's opened, and the words that open
/// the rest.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Preview {
    pub kept: String,
    pub more: String,
}

/// Whether `item` has anything to show under its line: what a tool printed or changed, a picture it
/// gave back, an MCP tool's call, a thought's words, a list of to-dos.
pub fn opens(item: &Item) -> bool {
    match &item.body {
        ItemBody::Tool(tool) => {
            printed(tool).is_some()
                || patch_of(tool).is_some()
                || tool.images.iter().any(Attachment::is_picture)
                || tool.family == ToolFamily::Mcp
        }
        ItemBody::Reasoning(text) => !text.text.trim().is_empty(),
        ItemBody::Todos(_) => true,
        _ => false,
    }
}

/// A change it made, if it made one.
pub fn patch_of(tool: &Tool) -> Option<&[Hunk]> {
    tool.patch.as_deref().filter(|patch| !patch.is_empty())
}

/// Counts lines added and removed across unified diff `patch` hunks.
pub fn patch_counts(patch: &[Hunk]) -> (usize, usize) {
    let mut added = 0;
    let mut removed = 0;
    for hunk in patch {
        for line in &hunk.lines {
            if line.starts_with('+') {
                added += 1;
            } else if line.starts_with('-') {
                removed += 1;
            }
        }
    }
    (added, removed)
}

/// What it printed, which shows where it changed nothing; none if it printed nothing.
pub fn printed(tool: &Tool) -> Option<&str> {
    (tool.output.as_deref()).filter(|output| patch_of(tool).is_none() && !output.trim().is_empty())
}

/// What an MCP tool was given, laid out to be read, which shows once all of it does.
pub fn call(tool: &Tool) -> Option<String> {
    (tool.family == ToolFamily::Mcp)
        .then(|| serde_json::to_string_pretty(&tool.input).ok())
        .flatten()
}

/// The few lines of what `tool` printed that show until it's opened: a command's last, as they
/// say how it went, or any other tool's first. None when it printed nothing, and when all of it
/// shows, as it does when no more than one line would be left out.
pub fn preview(tool: &Tool) -> Option<Preview> {
    let output = printed(tool)?.trim_end();
    let hidden = output.lines().count().saturating_sub(PREVIEW_LINES);
    if hidden <= 1 {
        return None;
    }
    let kept = if tool.family == ToolFamily::Command {
        let breaks = output.rmatch_indices('\n').nth(PREVIEW_LINES - 1);
        breaks.map_or(output, |(at, _)| &output[at + 1..])
    } else {
        let breaks = output.match_indices('\n').nth(PREVIEW_LINES - 1);
        breaks.map_or(output, |(at, _)| &output[..at])
    };
    Some(Preview {
        kept: kept.to_owned(),
        more: more_lines(hidden),
    })
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::*;

    fn tool(family: ToolFamily, output: &str) -> Tool {
        Tool {
            name: "tool".to_owned(),
            family,
            label: "tool".to_owned(),
            input: Value::Null,
            output: Some(output.to_owned()),
            exit_code: None,
            patch: None,
            files: Vec::new(),
            server: None,
            images: Vec::new(),
        }
    }

    #[test]
    fn a_commands_last_lines_show_and_any_other_tools_first_and_the_rest_are_counted() {
        let printed = (1..=11).map(|at| format!("line {at}")).collect::<Vec<_>>();
        let printed = format!("{}\n\n", printed.join("\n"));
        let preview = |family| preview(&tool(family, &printed));
        let shown = |kept: &str| {
            Some(Preview {
                kept: kept.to_owned(),
                more: "7 more lines".to_owned(),
            })
        };
        assert_eq!(
            preview(ToolFamily::Command),
            shown("line 8\nline 9\nline 10\nline 11")
        );
        assert_eq!(
            preview(ToolFamily::Read),
            shown("line 1\nline 2\nline 3\nline 4")
        );
    }

    #[test]
    fn a_line_left_out_is_shown_instead() {
        assert_eq!(preview(&tool(ToolFamily::Command, "1\n2\n3\n4\n5")), None);
        let six = preview(&tool(ToolFamily::Command, "1\n2\n3\n4\n5\n6"));
        assert_eq!(
            six.map(|preview| preview.more),
            Some("2 more lines".to_owned())
        );
    }
}
