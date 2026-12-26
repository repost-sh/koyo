//! Bubbles of every size: a word, a line, a paragraph, a list, and an answer with a table and code,
//! that last at each width a chat has.

use koyo_agent::ids::{ThreadId, Time};
use koyo_agent::methods::Seen;
use koyo_agent::model::ItemBody;

use super::Check;
use crate::settings::{self, ChatWidth};
use crate::visual::{Result, prompt};

/// Short messages, one after the other in a chat: the fake provider says each back.
const SHORT: [&str; 4] = [
    "Ok",
    "Is it on?",
    "Run the tests twice, please",
    "👍",
];

const PARAGRAPH: &str = "The ledger's test fails about once in forty runs, always in the evening, and \
    never on my machine. I think two of them share a folder and one deletes it while the other \
    still reads, but I haven't caught it doing so. Find out which two they are, give each a folder \
    of its own, and run the suite until you trust it.";

const LISTED: &str = "Before we ship, in this order:\n\n1. Run the suite **200 times** with seed \
    `7731`\n2. Read [the release notes](https://koyo.codes)\n3. Tag it\n\n- [x] Changelog\n- [ ] \
    Notarized\n\n> Nothing goes out on a Friday.";

const TABLED: &str = "Here's how the topics are laid out.\n\n| Topic | Who publishes | Who consumes \
    |\n|---|---|---|\n| `external.common` (partitioned, 32) | router, retry-scheduler, transformer \
    | `forwarder-external`, one Shared subscription |\n| `replay.external.<job>` | replay-manager | \
    `forwarder-external-rate-limited` |\n\n```sql\nSELECT count(*) FROM forwarder WHERE status = \
    'active' AND id !~ '^c[a-z0-9]{24}$' ORDER BY created_at;\n```\n\nConfirm it against production \
    before the migration.";

impl Check {
    /// Chat `id` as a person comes back to it, who last saw it as its second answer came.
    fn unread(&mut self, id: &ThreadId) -> Result<()> {
        let view = self.view(id)?;
        let thread = (self.drawn.cx)
            .read(|cx| view.read(cx).showing().map(|shown| shown.thread.clone()))
            .ok_or("the chat shows nothing")?;
        let answers: Vec<Time> = self.drawn.cx.read(|cx| {
            let items = thread.read(cx).replica().map(|replica| replica.items.as_slice());
            (items.unwrap_or_default().iter())
                .filter(|item| matches!(item.body, ItemBody::AssistantText(_)))
                .filter_map(|item| item.at.clone())
                .collect()
        });
        let [_, before, .., at] = answers.as_slice() else {
            return Err(format!("{} answers have a time", answers.len()));
        };
        let seen = Seen {
            before: Some(before.clone()),
            at: at.clone(),
        };
        (self.drawn.cx).update(|cx| thread.update(cx, |thread, cx| thread.came_back(seen, cx)));
        self.both("bubbles-unread")
    }

    pub(super) fn bubbles(&mut self) -> Result<()> {
        let [first, rest @ ..] = SHORT;
        let id = self.chat(prompt(first))?;
        for said in rest {
            self.drawn.send(&id, prompt(said))?;
            self.settled(&id)?;
        }
        self.both("bubbles-short")?;
        self.unread(&id)?;
        self.chat(prompt(PARAGRAPH))?;
        self.both("bubbles-paragraph")?;
        self.chat(prompt(LISTED))?;
        self.both("bubbles-list")?;
        self.chat(prompt(TABLED))?;
        for (width, name) in [
            (ChatWidth::Full, "bubbles-table-full"),
            (ChatWidth::Wide, "bubbles-table-wide"),
            (ChatWidth::Narrow, "bubbles-table"),
        ] {
            (self.drawn.cx)
                .update(|cx| settings::update(cx, |settings| settings.chat_width = width));
            self.both(name)?;
        }
        Ok(())
    }
}
