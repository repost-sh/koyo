/**
 * What the fake answers a turn that starts `Show your markdown` with, for a chat's look to be
 * checked as an agent's would read (the phone's UI journey): it thinks for a few seconds, does
 * the work `Show your work` does, and answers with markdown that holds what a chat sets apart
 * from its words: headings, lists of each kind, a quote, code inline and in a block, a table, a
 * rule, a link and a picture.
 */

/** What a turn starts with for the fake to think a while, work, and answer in markdown. */
export const SHOW_MARKDOWN = "Show your markdown";

/** How long the fake thinks before it works, so its thinking is seen at work. */
export const THINKING_MS = 4000;

/** What the fake thinks before it works: lines, the last of which its line says. */
export const THOUGHT = [
  "Headings, a list, code and a table say it best.",
  "The answer should say what changed, how it was checked, and what's left.",
].join("\n");

/** The answer: markdown with one of each thing a chat sets apart. */
export const MARKDOWN = `# Keeping the last line

The **last line** of a file went missing when no newline ended it, and an *empty* file read as ~~one line~~ none. \`lines()\` now keeps it, as [the docs for split](https://doc.rust-lang.org/std/primitive.str.html#method.split) say it should.

## What changed

- \`lines()\` takes off one trailing newline, then splits
  - a Windows ending stays on its line
  - an empty text has no lines
- A test keeps the last line

1. Read \`src/lines.rs\`
2. Fixed the split
3. Ran the tests

### Left to do

- [x] Keep the last line
- [x] Test it
- [ ] Note it in the changelog

> A newline ends a line; it doesn't start the next one.

\`\`\`rust
pub fn lines(text: &str) -> Vec<&str> {
    let trimmed = text.strip_suffix('\\n').unwrap_or(text);
    trimmed.split('\\n').collect()
}
\`\`\`

| Test | Before | After |
|:-----|:------:|------:|
| \`empty_text_has_no_lines\` | passed | passed |
| \`the_last_line_is_kept\` | failed | passed |
| \`windows_endings_stay\` | passed | passed |

---

![The test run](https://example.com/test-run.png)
`;
