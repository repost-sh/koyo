#[derive(Debug, PartialEq, Eq)]
pub struct Rule {
    pub name: &'static str,
    pub fix: &'static str,
}

pub static COMMENT: Rule = Rule {
    name: "comment",
    fix: "Koyo's source has no comments. Delete each one and say it where a program checks it:
  what the code does             a clearer name for the function, variable or type
  a condition that must hold     a type that cannot hold the wrong value, or a test named for it
  why a lint is silenced         #[expect(the_lint, reason = \"why\")]
  why an unsafe block is sound   // SAFETY: why, directly above the unsafe, the one comment allowed
To delete them all: script/cargo run -q -p koyo-hygiene -- --fix",
};

pub static SAFETY: Rule = Rule {
    name: "safety",
    fix: "A // SAFETY: comment argues for one unsafe block or impl and sits directly above it.
Move it there, or delete it if the code below it is safe.",
};

pub static NEW_EDGE: Rule = Rule {
    name: "new edge",
    fix: "The import closes a cycle between the koyo crate's top-level modules: the module
it reaches reaches back, so neither changes without the other. Don't add it. Take what the code
needs as an argument or an event instead, or move the item into a module that doesn't reach back.",
};

pub static GONE_EDGE: Rule = Rule {
    name: "gone edge",
    fix: "The edge no longer lies on a cycle, so its line leaves koyo-rs/module-edges.txt:
script/cargo run -q -p koyo-hygiene -- --prune",
};

pub static ADDED_EDGE: Rule = Rule {
    name: "added edge",
    fix: "koyo-rs/module-edges.txt only shrinks, and the last commit's list lacks this line. Change
the code so the edge closes no cycle; --prune then takes the line off. An import in a file git
finds renamed, or of one, keeps its line by its modules' new names, in place of the old line.",
};

pub static BLOCKING_CALL: Rule = Rule {
    name: "blocking call",
    fix: "The main thread draws Koyo's frames and runs the browser engine, so the koyo crate, the
browser host and koyo-host read files, probe paths, start and wait on processes, and wait on an
executor or a park only where a `Blocking` (koyo-host/src/blocking.rs, which the app's
koyo/src/blocking.rs lends, and koyo-browser-host/src/blocking.rs) is in scope, which code on the
main thread isn't handed: in a function that takes one, or in the closure blocking::spawn,
thread, on_quit or in_test lends one to. Take `may: Blocking<'_>` from the caller if it has one,
and the callers of yours inherit the rule. Otherwise start the work with
blocking::spawn(cx.background_executor(), |may| work(may)), or in the browser host and koyo-host
blocking::thread, and show what it returns when it lands. A file on its crate's list
(koyo-rs/blocking-debt.txt, koyo-rs/blocking-debt-browser-host.txt,
koyo-rs/blocking-debt-host.txt) holds no more such calls outside a Blocking's scope than its line
allows.",
};

pub static LAUNCH: Rule = Rule {
    name: "launch read",
    fix: "blocking::at_launch holds the main thread before the first window, and only a crate's
root (koyo/src/main.rs, koyo-browser-host/src/lib.rs, koyo-host/src/lib.rs) may:
no debt allows it elsewhere. Take `may: Blocking<'_>` from the root's launch instead, or read
with blocking::spawn once the window is up.",
};

pub static FORGED: Rule = Rule {
    name: "forged blocking",
    fix: "Blocking::lent makes the right to block out of nothing, so only a crate's own
blocking.rs (koyo-host/src/blocking.rs, koyo/src/blocking.rs) calls it, to build the functions
that lend one for one call of a closure where blocking is fine: blocking::spawn, thread, on_quit,
at_launch, in_test; no debt allows it elsewhere. Take `may: Blocking<'_>` from the caller, or
start the work with one of those.",
};

pub static EXECUTOR: Rule = Rule {
    name: "executor blocking",
    fix: "An app control executor (koyo/src/control/exec/) reaches this Mac only through the
`Mac` its caller's `Seen` lends it, and so blocks only through it: it calls no blocking::spawn,
thread or on_quit of its own, and no debt allows one. Take `mac: Mac<'_>` from its arm in
`exec::run` (seen.mac()), and start the work with mac.blocks().spawn(cx.background_executor(),
|may| work(may)) or mac.blocks().on_quit.",
};

pub static GONE_CALL: Rule = Rule {
    name: "gone call",
    fix: "The file holds fewer blocking calls than its crate's list allows it, so its line comes
down, or off once it holds none: script/cargo run -q -p koyo-hygiene -- --prune",
};

pub static ADDED_CALL: Rule = Rule {
    name: "added call",
    fix: "A crate's list of blocking calls only shrinks, and the last commit's list lacks this
line or allows the file fewer calls. Move the calls onto a `Blocking` instead; --prune then lowers
the line. A file git finds renamed keeps its line by its new path, in place of the old line.",
};

pub static ELLIPSIS: Rule = Rule {
    name: "ellipsis",
    fix: "Koyo writes no ellipsis, U+2026 or three dots, where a person reads it, and any string
a workspace crate's build, the agent host or the phone app holds may get there: the window, a
chat, where an agent's tool answers show too, or a terminal, as a script's line or a command's
usage. A log line (the log crate's macros) and another program's argument (arg, args) never do,
and keep their dots. Say in words what the dots stood for:
  a menu item or a button   its action alone, as \"Settings\"
  a placeholder             its words alone, as \"Ask Claude\"
  work under way            its words beside a spinner; in the koyo crate a checklist line,
                            Line::marked(Mark::Working, words), or modal::spinner beside them
  text cut short            what was left out, as \"and 3 more\", or the cut alone
  a command's usage         words, or syntax with no dots, as \"[ARGS]\"
Text cut to fit its room is cut with no mark: Clippy's disallowed-methods names the cut to use
in place of gpui's truncate and text_ellipsis.",
};

pub static RULES: [&Rule; 12] = [
    &COMMENT,
    &SAFETY,
    &NEW_EDGE,
    &GONE_EDGE,
    &ADDED_EDGE,
    &BLOCKING_CALL,
    &LAUNCH,
    &FORGED,
    &EXECUTOR,
    &GONE_CALL,
    &ADDED_CALL,
    &ELLIPSIS,
];
