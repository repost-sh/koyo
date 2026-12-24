//! A timeline row of work (`docs/chat.md` 5.3): tools one after the other as one line of what
//! they did, each of them a line that opens on what it gave back; or a step of a kind the person
//! sees more of, on a row of its own with as much of what it gave back as they chose.

use gpui_kit::assets::IconName;
use gpui_kit::base::SelectableText;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, Div, InteractiveElement as _, IntoElement, ParentElement as _, SharedString,
    StatefulInteractiveElement as _, Styled, div, px,
};
use koyo_agent::details::{self, Preview, call, opens, patch_of, printed};
use koyo_agent::ids::ItemId;
use koyo_agent::model::{Item, ItemBody, ItemStatus, Todo, TodoStatus, Tool, ToolFamily};
use koyo_agent::pictures;
use koyo_agent::replica::Replica;
use koyo_agent::timeline::RowId;
use koyo_agent::verbosity::Shows;
use koyo_agent::words::{THOUGHT, work_line, work_summary};

use super::output::{block, counts, diff, patch_counts};
use super::rows::{Drawing, chevron, disclosure, word_button};
use crate::shell::{cut_to_fit, icon};
use crate::theme::Palette;

/// How far what a step gave back is in from its line: past the line's mark.
const INDENT: f32 = 21.;

/// The work at `items`: its one line, or a summary that opens on one line for each.
pub(super) fn group(
    drawing: &Drawing,
    replica: &Replica,
    items: &[usize],
    id: &RowId,
    index: usize,
) -> AnyElement {
    let lines: Vec<&Item> = (items.iter())
        .filter_map(|item| replica.items.get(*item))
        .collect();
    match lines.as_slice() {
        [only] => line(drawing, only, index).into_any_element(),
        several => summary(drawing, several, id, index).into_any_element(),
    }
}

fn summary(drawing: &Drawing, lines: &[&Item], id: &RowId, index: usize) -> Div {
    let p = drawing.p;
    let open = drawing.open.contains(id);
    let failed = lines.iter().any(|item| item.status == ItemStatus::Failed);
    div()
        .flex()
        .flex_col()
        .gap(px(6.))
        .child(
            disclosure(("chat-work", index), p)
                .child(work_summary(lines.iter().copied()))
                .when(failed, |row| {
                    row.child(
                        div()
                            .text_color(p.danger)
                            .child(icon(IconName::CircleX, 12.)),
                    )
                })
                .child(chevron(open))
                .on_click(drawing.opens(id.clone(), index)),
        )
        .when(!open, |row| {
            let had = lines.iter().copied().flat_map(pictures::of);
            row.children(
                lines
                    .first()
                    .and_then(|first| drawing.pictures(&first.id.0, had)),
            )
        })
        .when(open, |row| {
            row.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .pl_3()
                    .border_l_1()
                    .border_color(p.hairline)
                    .children(lines.iter().map(|item| line(drawing, item, index))),
            )
        })
}

/// One item of work: what it did, and as much of what it gave back as shows, its pictures small until
/// it's opened.
fn line(drawing: &Drawing, item: &Item, index: usize) -> Div {
    let p = drawing.p;
    let id = RowId::Item(item.id.clone());
    let opens_up = opens(item);
    let shows = drawing.shows(item, &id);
    let open = opens_up && shows != Shows::Line;
    let opens = drawing.opens(id, index);
    let says = match &item.body {
        ItemBody::Reasoning(_) if open => THOUGHT.to_owned(),
        _ => work_line(item, &drawing.cwd),
    };
    let color = if item.status == ItemStatus::Failed {
        p.danger
    } else {
        p.muted
    };
    let thought = matches!(item.body, ItemBody::Reasoning(_));
    let head = div()
        .id(SharedString::from(format!("work-{}", item.id)))
        .flex()
        .items_center()
        .gap_2()
        .min_w_0()
        .text_sm()
        .text_color(color)
        .child(div().flex_shrink_0().child(icon(mark_of(item), 13.)))
        .child(
            cut_to_fit(SelectableText::new(
                SharedString::from(format!("work-says-{}", item.id)),
                says,
            ))
            .when(thought, Styled::italic),
        )
        .children(changed(item, p))
        .when(item.status == ItemStatus::Declined, |row| {
            row.child(div().flex_shrink_0().text_xs().child("Declined"))
        })
        .when(opens_up, |row| {
            row.cursor_pointer()
                .hover(|row| row.text_color(p.text))
                .child(div().flex_shrink_0().child(chevron(open)))
                .on_click(opens)
        });
    let given = if open && shows == Shows::All {
        drawing.whole(&item.id.0, pictures::of(item))
    } else {
        drawing.pictures(&item.id.0, pictures::of(item))
    };
    div()
        .flex()
        .flex_col()
        .gap_1()
        .child(head)
        .when(open, |row| {
            row.children(details(drawing, item, shows, index))
        })
        .children(given.map(|pictures| pictures.pl(px(INDENT)).pt_0p5()))
}

/// How many lines an edit added and removed, beside its line.
fn changed(item: &Item, p: Palette) -> Option<Div> {
    let ItemBody::Tool(tool) = &item.body else {
        return None;
    };
    let (added, removed) = patch_counts(patch_of(tool)?);
    (added + removed > 0).then(|| counts(added, removed, p))
}

fn mark_of(item: &Item) -> IconName {
    match &item.body {
        ItemBody::Tool(tool) => tool_mark(tool.family),
        ItemBody::Reasoning(_) => IconName::Brain,
        ItemBody::Todos(_) => IconName::ListTodo,
        _ => IconName::Wrench,
    }
}

pub(super) fn tool_mark(family: ToolFamily) -> IconName {
    match family {
        ToolFamily::Command => IconName::SquareTerminal,
        ToolFamily::Read => IconName::FileText,
        ToolFamily::Edit => IconName::FilePen,
        ToolFamily::Search => IconName::Search,
        ToolFamily::Web => IconName::Globe,
        ToolFamily::Mcp => IconName::Plug,
        ToolFamily::Agent => IconName::Bot,
        ToolFamily::Todo => IconName::ListTodo,
        ToolFamily::Skill => IconName::Sparkles,
        ToolFamily::Other => IconName::Wrench,
    }
}

fn details(drawing: &Drawing, item: &Item, shows: Shows, index: usize) -> Option<AnyElement> {
    let p = drawing.p;
    let inner = match &item.body {
        ItemBody::Tool(tool) => {
            tool_details(drawing, &item.id, tool, shows, index).into_any_element()
        }
        ItemBody::Reasoning(text) => div()
            .text_sm()
            .italic()
            .text_color(p.muted)
            .child(SelectableText::new(
                SharedString::from(format!("thought-{}", item.id)),
                text.text.trim().to_owned(),
            ))
            .into_any_element(),
        ItemBody::Todos(todos) => todo_list(&item.id, &todos.todos, p).into_any_element(),
        _ => return None,
    };
    Some(div().pl(px(INDENT)).child(inner).into_any_element())
}

/// What a tool gave back: its diff, or what it printed, all of it or a few lines; and what an MCP
/// tool was given, once all of it shows.
fn tool_details(drawing: &Drawing, id: &ItemId, tool: &Tool, shows: Shows, index: usize) -> Div {
    let p = drawing.p;
    let all = shows == Shows::All;
    let input = all.then(|| call(tool)).flatten();
    let patch = patch_of(tool);
    let output = printed(tool);
    let colours = drawing.colours.get(id).map(AsRef::as_ref);
    let preview = (!all).then(|| details::preview(tool)).flatten();
    let last = tool.family == ToolFamily::Command;
    div()
        .flex()
        .flex_col()
        .gap_1()
        .children(input.map(|input| block(format!("input-{id}"), &input, p)))
        .children(patch.map(|patch| diff(id, patch, colours, p)))
        .children(output.map(|output| match preview {
            Some(preview) => cut(drawing, id, preview, last, index).into_any_element(),
            None => block(format!("output-{id}"), output, p).into_any_element(),
        }))
        .when_some(tool.exit_code.filter(|code| *code != 0), |row, code| {
            row.child(
                div()
                    .text_xs()
                    .text_color(p.danger)
                    .child(format!("Exited with {code}")),
            )
        })
}

/// The few lines of what a tool gave back that `preview` keeps, and its words that open all of
/// it: over a command's last lines, as they say how it went, or under any other tool's first.
fn cut(drawing: &Drawing, id: &ItemId, preview: Preview, last: bool, index: usize) -> Div {
    let p = drawing.p;
    let more = word_button(SharedString::from(format!("more-{id}")), preview.more, p)
        .on_click(drawing.opens(RowId::Item(id.clone()), index));
    let (above, below) = if last {
        (Some(more), None)
    } else {
        (None, Some(more))
    };
    div()
        .flex()
        .flex_col()
        .gap_1()
        .children(above)
        .child(block(format!("output-{id}"), &preview.kept, p))
        .children(below)
}

fn todo_list(id: &ItemId, todos: &[Todo], p: Palette) -> Div {
    let rows = todos.iter().enumerate().map(|(at, todo)| {
        let (mark, color) = match todo.status {
            TodoStatus::Completed => (IconName::CircleCheck, p.muted),
            TodoStatus::InProgress => (IconName::LoaderCircle, p.text),
            TodoStatus::Pending => (IconName::Circle, p.muted),
        };
        div()
            .flex()
            .items_center()
            .gap_2()
            .text_color(color)
            .child(icon(mark, 13.))
            .child(SelectableText::new(
                SharedString::from(format!("todo-{id}-{at}")),
                todo.text.clone(),
            ))
    });
    div().flex().flex_col().gap(px(3.)).text_sm().children(rows)
}
