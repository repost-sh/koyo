# Koyo

A check enforces every rule in this file. `script/lint` runs all of them, and git runs
`script/lint` before each commit through `script/hooks/pre-commit`. `script/check` adds the
tests.

A rule that no check enforces does not belong here. When the same mistake is corrected a
second time, add the check first, then the row.

## Rules

| Rule | Enforced by | To fix |
|---|---|---|
| No plain comment (`//`, `/* */`) in Rust, TypeScript or Swift source. The exceptions are `// SAFETY:` directly above the `unsafe` it argues for, and the `// swift-tools-version:` line a Swift package's manifest starts with. | `koyo-rs/koyo-hygiene`, run by `script/hygiene` | The output says what to write instead. `script/cargo run -q -p koyo-hygiene -- --fix` deletes them. |
| The shipped builds of the koyo crate, of the browser host (`koyo-browser-host`, which runs on the app's main thread) and of `koyo-host` (what the app shares with a headless host) read files, probe paths, start or wait on processes, and wait on an executor or a park only where a `Blocking` (`koyo-host/src/blocking.rs`, which `koyo/src/blocking.rs` builds on, and `koyo-browser-host/src/blocking.rs`) is in scope: in a function that takes one, or in the closure `blocking::spawn`, `thread`, `on_quit`, `at_launch` or `in_test` lends one to. Code on the main thread isn't handed one, `at_launch` is the crate root's alone (`main.rs`, the hosts' `lib.rs`), and `Blocking::lent` the crate's own `blocking.rs`'s. `koyo-host/src/logs/sink.rs` is the one other file that may. | `koyo-rs/koyo-hygiene`, run by `script/hygiene`, with `koyo-rs/blocking-debt.txt`, `koyo-rs/blocking-debt-browser-host.txt` and `koyo-rs/blocking-debt-host.txt` for the files that still do | Take `may: Blocking<'_>` from the caller, or start the work with `blocking::spawn` (in the hosts, `blocking::thread`). A listed file may lose calls but not gain them, and `script/cargo run -q -p koyo-hygiene -- --prune` lowers its line. |
| No Rust file over 500 lines. | `script/hygiene`, with `koyo-rs/hygiene-allow.txt` for the files already over | Split the file by what it does. A listed file may shrink but not grow. |
| No Rust function over 100 lines. | Clippy `too_many_lines`, set in `koyo-rs/clippy.toml` | Split the function. |
| No new import edge that closes a cycle between the `koyo` crate's top-level modules. `koyo-rs/module-edges.txt` lists the edges on a cycle today, and only shrinks. | `koyo-rs/koyo-hygiene` with `koyo-rs/module-edges.txt`, run by `script/hygiene` | Take what the module needs as an argument or event, or move the item. An edge that no longer closes a cycle comes off with `script/cargo run -q -p koyo-hygiene -- --prune`. |
| A lint is never switched off. An exception is `#[expect(lint, reason = "...")]` on the one expression. | Clippy `allow_attributes` and `allow_attributes_without_reason` | Fix the code, or write the `#[expect]` with its reason. |
| No `unwrap`, `expect`, `panic!`, `println!` or `eprintln!` outside tests, and no `todo!`, `unimplemented!`, `unreachable!` or `dbg!` anywhere. | `[workspace.lints.clippy]` in `koyo-rs/Cargo.toml` | Return the error to the caller. |
| No `std::thread::sleep`, `std::process::exit` or `std::process::abort`, no `CommandExt` call that forks the app, and no `refresh_windows` or `AsyncApp::refresh`, which rebuild every view of every window. | `disallowed-methods` in `koyo-rs/clippy.toml` | The lint prints the replacement. |
| Clippy's pedantic group passes with every warning an error. | `script/lint` | Fix what Clippy names. |
| TypeScript has no `as`, no `any` and no `@ts-` comment. Switches are exhaustive and conditions are booleans. A file has at most 500 lines, a function at most 4 parameters and 4 levels of nesting. | `koyo-js/eslint.config.ts` and `koyo-js/tsconfig.base.json`, run by `script/lint` | Fix what ESLint or tsc names. |
| Swift is laid out as swift-format writes it, under `koyo-swift/.swift-format`. | `script/swift-format lint`, run by `script/lint` on macOS | `script/swift-format format` rewrites the phone's Swift as it would. |
| No Swift file over 500 lines, and no Swift function over 100. | SwiftLint's `file_length` and `function_body_length` in `koyo-swift/.swiftlint.yml`, run by `script/swiftlint` | Split the file by what it does, or the function. |
| Swift has no force unwrap, `try!`, `as!` or implicitly unwrapped optional; no `fatalError`, `precondition` or `assert`; no `print`, `debugPrint`, `dump` or `NSLog`; and no blocking `sleep`. | SwiftLint, `koyo-swift/.swiftlint.yml`, run by `script/swiftlint` | Return the error to the caller, log with `os.Logger`, await `Task.sleep`. |
| SwiftLint's other rules that `koyo-swift/.swiftlint.yml` lists pass with every warning an error: among them, a file is named for a type it declares. | `script/swiftlint` (`--strict`), run by `script/lint` on macOS | Fix what SwiftLint names. |
| KoyoKit is three layers, each a target of its package: KoyoWire, what the core says and is asked, depends on nothing of Koyo's; KoyoPhone, the core and the phone's model, on KoyoWire and the core, and imports neither SwiftUI nor UIKit; KoyoKit, the screens, on both. | The targets' dependencies in `koyo-swift/KoyoKit/Package.swift`, and SwiftLint's `no_ui_below_screens` | Take what the lower layer needs as an argument, or move the item to the layer it belongs in. |
| The phone's Swift compiles with no warning, in the app and in KoyoKit. | `SWIFT_TREAT_WARNINGS_AS_ERRORS` in `koyo-swift/Koyo.xcconfig` and `treatAllWarnings(as: .error)` in `koyo-swift/KoyoKit/Package.swift`, in every build `script/phone` makes | Fix what the compiler names. |
| No ellipsis, "…" or "...", in text a person reads: in no string of a workspace crate's build (tests left out), of the agent host's `src` or of the phone app's source, and in no word of a script a build carries by `include_str!`. A log line (the `log` macros) and another program's argument (`arg`, `args`) may have one. No text is cut with gpui's `truncate` or `text_ellipsis`, which draw one. | `koyo-rs/koyo-hygiene`, run by `script/hygiene`; Clippy `disallowed-methods` in `koyo-rs/clippy.toml` for the cut | The output says what to write instead: a menu item or a button its action alone, work under way its words beside a spinner, text cut short what was left out. Cut text to fit with `koyo/src/cut.rs`. |
| The wire's schema, `proto/`, keeps Buf's rules (`STANDARD` and `COMMENTS`), is laid out as `buf format` writes it, and takes nothing away that the last commit had: no field, method or message removed, renumbered or retyped, no field number reused. | `script/buf`, run by `script/lint` | Fix what Buf names. A field that goes is `reserved`, its number and name never used again. |
| Generated TypeScript is what `script/buf generate` writes from `proto/` (`proto/buf.gen.yaml`): `koyo-js/koyo-agent-host/src/gen`, which nothing edits by hand. | `script/lint` | Run `script/buf generate`. |
| A daemon's version is settled whenever its sources change. | `script/daemon-version` | Run `script/daemon-version bump` if a running daemon must restart for the change, or `keep` if it need not. |

## Decisions the rules rest on

- An empty arrow function or plain function is allowed in TypeScript. ESLint's
  `no-empty-function` asks for a comment inside one, and the source has no comments.
