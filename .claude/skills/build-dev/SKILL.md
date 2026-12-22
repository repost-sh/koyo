---
name: build-dev
description: Build Koyo Dev from the working tree and install it as /Applications/Koyo Dev.app, so the person can try the current changes. Use when asked to "build dev", "build the koyo dev", "install Koyo Dev", "put it in Applications so I can test it", or /build-dev.
---

# Build Koyo Dev into Applications

`script/install-dev` does the whole job: it bundles the working tree as Koyo Dev (`script/bundle --dev`), quits a running Koyo Dev, replaces `/Applications/Koyo Dev.app`, checks its signature and registers it with Launch Services. Koyo Dev has its own bundle id (`codes.koyo.desktop.dev`), data, logs and MCP port (6273), so `/Applications/Koyo.app` is never touched. Settings, chats and profiles of Koyo Dev survive a rebuild.

## Steps

1. Run the build in a Koyo terminal, not in Bash: it takes several minutes and the person can watch it.
   - `mcp__koyo__terminal_open` with `cwd` the repository root and `command: "script/install-dev"`; it answers the terminal's handle, which the calls below take. Add `--open` (`script/install-dev --open`) only when the person asked for the app to be opened once it's installed.
   - `mcp__koyo__terminal_wait` for the text `Installed /Applications/Koyo Dev.app`, with a long timeout (the first build of the day can take over ten minutes). Wait for the prompt too, so a failure isn't missed.
   - `mcp__koyo__terminal_read` the end of its output.
2. Check the result from Bash:
   - `codesign --verify --strict "/Applications/Koyo Dev.app"` exits 0.
   - `stat -f '%Sm' "/Applications/Koyo Dev.app"` shows it was just replaced.
3. Tell the person it's installed, with its path, and that it opens from Applications or Spotlight as "Koyo Dev". Say if it was opened.

## When it fails

- Report the first compiler or bundling error from the terminal output, with its file and line. Don't route around it: fix the cause in the code if it's part of the work in hand, otherwise stop and say what's missing.
- "Koyo Dev is still running; quit it and re-run" means Koyo Dev didn't quit within ten seconds. Ask the person to quit it (or save their work in it), then run the build again.
- The script doesn't run `script/lint` or the tests. Run them first when the build follows code changes the person hasn't seen pass.
