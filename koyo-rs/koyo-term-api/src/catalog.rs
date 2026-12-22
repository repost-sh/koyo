//! The operation catalog: what a terminal can be
//! asked to do, each operation with its name, title, description, scope, hints and argument
//! schema. The MCP lists its tools from here, with no code of its own per tool, and
//! [`crate::exec::Executor`] carries them out.

pub mod args;

use schemars::JsonSchema;
use serde_json::Value;

/// What a caller may do, granted per client.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Scope {
    /// List, read, wait, logs.
    Read,
    /// Open, send, resize.
    Write,
    /// Close a terminal, its own as it runs, any other's once its program ended.
    Manage,
    /// Close a terminal someone else opened while its program runs.
    Destructive,
}

impl Scope {
    pub fn name(self) -> &'static str {
        match self {
            Scope::Read => "terminal.read",
            Scope::Write => "terminal.write",
            Scope::Manage => "terminal.manage",
            Scope::Destructive => "terminal.destructive",
        }
    }

    /// What an agent the app launched may do without asking.
    pub const AGENT: [Scope; 3] = [Scope::Read, Scope::Write, Scope::Manage];
}

/// What an operation does to the world, as the MCP's tool annotations say it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hints {
    pub read_only: bool,
    pub destructive: bool,
    pub idempotent: bool,
}

const READS: Hints = Hints {
    read_only: true,
    destructive: false,
    idempotent: true,
};
const WRITES: Hints = Hints {
    read_only: false,
    destructive: false,
    idempotent: false,
};
const SETS: Hints = Hints {
    read_only: false,
    destructive: false,
    idempotent: true,
};
const ENDS: Hints = Hints {
    read_only: false,
    destructive: true,
    idempotent: true,
};

pub struct Operation {
    pub name: &'static str,
    pub title: &'static str,
    pub description: &'static str,
    pub scope: Scope,
    pub hints: Hints,
    schema: fn() -> Value,
}

impl Operation {
    /// The JSON Schema of the operation's arguments.
    pub fn input_schema(&self) -> Value {
        (self.schema)()
    }
}

fn schema<T: JsonSchema>() -> Value {
    serde_json::to_value(schemars::schema_for!(T)).unwrap_or_default()
}

/// Every operation, in the order the MCP lists them.
pub const CATALOG: &[Operation] = &[
    Operation {
        name: "terminal_list",
        title: "List terminals",
        description: "The terminals open in a worktree, yours unless told otherwise: each \
                      one's handle, title, status, who holds it and its last screen line.",
        scope: Scope::Read,
        hints: READS,
        schema: schema::<args::ListArgs>,
    },
    Operation {
        name: "terminal_open",
        title: "Open a terminal",
        description: "Opens a terminal running a command, or the login shell, in Koyo's window. \
                      Answers its handle, `terminal.terminal`, which every other terminal tool \
                      takes. It stays until you close it.",
        scope: Scope::Write,
        hints: WRITES,
        schema: schema::<args::OpenArgs>,
    },
    Operation {
        name: "terminal_send",
        title: "Send input to a terminal",
        description: "Types text, pastes, presses keys, then Enter; `then` waits and reads in \
                      the same call. To run a command in a shell: `text`, `enter: true` and \
                      `then: { wait: { for: \"prompt\" }, read: {} }`. To stop what runs: \
                      `keys: [\"ctrl+c\"]`.",
        scope: Scope::Write,
        hints: WRITES,
        schema: schema::<args::SendArgs>,
    },
    Operation {
        name: "terminal_read",
        title: "Read a terminal",
        description: "The screen as text with its size, cursor and status, or, with \
                      `mode: \"stream\"`, the output written since a cursor. Reads on for 2 \
                      minutes after the terminal closed.",
        scope: Scope::Read,
        hints: READS,
        schema: schema::<args::ReadArgs>,
    },
    Operation {
        name: "terminal_wait",
        title: "Wait for a terminal",
        description: "Waits until the terminal is as `for` says, instead of sleeping or \
                      polling. Running out of time answers `met: false`. `exit` says how its \
                      program ended, once it has, also for 2 minutes after the terminal \
                      closed; `lastExit` is the shell's last command's exit code.",
        scope: Scope::Read,
        hints: READS,
        schema: schema::<args::WaitArgs>,
    },
    Operation {
        name: "terminal_log",
        title: "Read a terminal's logs",
        description: "The commands its shell ran with their exit codes (`commands`), or what \
                      people and agents did in it (`activity`), read on from a cursor.",
        scope: Scope::Read,
        hints: READS,
        schema: schema::<args::LogArgs>,
    },
    Operation {
        name: "terminal_resize",
        title: "Resize a terminal",
        description: "Pins the terminal at `cols` × `rows` for everyone who sees it, waits for \
                      its program to redraw and answers the new screen: how a full-screen \
                      program lays out at a size. `fill: true` gives it back to the person's \
                      pane, as your disconnecting does.",
        scope: Scope::Write,
        hints: SETS,
        schema: schema::<args::ResizeArgs>,
    },
    Operation {
        name: "terminal_close",
        title: "Close a terminal",
        description: "Closes a terminal, ending its program. One you didn't open closes only \
                      once its program ended.",
        scope: Scope::Manage,
        hints: ENDS,
        schema: schema::<args::CloseArgs>,
    },
];

pub fn operation(name: &str) -> Option<&'static Operation> {
    CATALOG.iter().find(|operation| operation.name == name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_operation_is_named_as_mcp_tools_are_and_has_an_object_schema() {
        for operation in CATALOG {
            let named = operation.name.len() <= 64
                && (operation.name.bytes()).all(|b| b.is_ascii_lowercase() || b == b'_');
            assert!(named, "{}", operation.name);
            let schema = operation.input_schema();
            assert_eq!(schema["type"], "object", "{}", operation.name);
            assert_eq!(schema["additionalProperties"], false, "{}", operation.name);
        }
        let send = operation("terminal_send").unwrap().input_schema();
        assert!(send["properties"]["keys"].is_object());
        assert!(send["properties"]["requestId"].is_object());
        let wait = operation("terminal_wait").unwrap().input_schema();
        assert_eq!(wait["required"], serde_json::json!(["terminal", "for"]));
    }

    /// An agent calls back with the handle it was given: every tool but the two that give one
    /// takes it, and says so.
    #[test]
    fn every_tool_on_a_terminal_requires_its_handle() {
        for operation in CATALOG {
            let schema = operation.input_schema();
            let required = schema["required"].as_array().cloned().unwrap_or_default();
            let gives = ["terminal_list", "terminal_open"].contains(&operation.name);
            assert_eq!(required.contains(&"terminal".into()), !gives, "{}", operation.name);
        }
    }

    /// What a wait on a terminal's status takes is what a list and a read say it is.
    #[test]
    fn a_wait_on_a_status_is_named_as_the_status() {
        use crate::Status;
        for status in [
            Status::Prompt,
            Status::Quiet,
            Status::Running,
            Status::NeedsInput,
            Status::Exited,
        ] {
            let word = serde_json::to_value(status).unwrap();
            assert!(serde_json::from_value::<args::WaitFor>(word.clone()).is_ok(), "{word}");
        }
    }
}
