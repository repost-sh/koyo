# Many things open: what Koyo costs with 100 of them

Written 2026-12-04 on `main`, from a goal the owner set: idle Koyo costs the same with 100
things open as with 1, and nothing out of sight costs the screen in front. Drafted with Claude.
Source of truth for the perf scenes, what they measured before and after, and why. Update it
when a scene, a target or a number changes.

Status marks: `[measured]`, `[decided]`, `[open]`.

---

## 1. The scenes [decided]

`.agents/skills/verify/bin/perf-scenes <pid> <scene> <label> [seconds]` runs one scene in the
verify skill's test Koyo (`.agents/skills/verify/SKILL.md`), on the agent desktop, then samples
every process of the instance with `script/perf-sample` and sums them per role
(`perf-roles.py`): the app, the browser engine's helpers, the terminal daemon and the agent host,
each with its CPU, wakeups a second (context switches, as `top` counts them) and memory
footprint, and the main thread's stalls, its run loop's turns of 50 ms or more
(`[koyo::stall]`, `koyo-rs/koyo/src/stall.rs`).

| Scene | What it opens | Held to |
| --- | --- | --- |
| `floor` | nothing | what the window costs idle |
| `terminals` | 100 idle terminals (`/bin/zsh -f`) | the daemon wakes under 20 times a second |
| `pages` | 100 pages of 100 sites (`p<n>.localhost`, a local server's static page), none shown | no worse than today's `main` |
| `chats-idle` | 100 chats, each shown once, then left idle; then 100 more | the app and the agent host wake under 50 times a second; memory per chat added stays flat |
| `chats-stream` | a chat of 2,000 items shown and streaming 200 tokens a second, while 5 chats out of sight stream as much | no stall of the main thread, and the shown chat at 60 frames a second (`docs/chat.md` 5.4) |

The bundle is built with `script/dev-bundle --no-run --features profiler`: the frame counts read
GPUI's journal of foreground work, which only a build with gpui-fast's `profiler` feature keeps
(Koyo's cargo feature `profiler`, which nothing shipped turns on). Each sample is 30 s, taken
after the scene has settled (20 s for terminals and chats, 45 s for pages, which an agent keeps
awake 5 s after opening, `docs/app-control.md`). The fake chat provider streams at a set rate
for these scenes: a turn starting `Stream <rate> tokens a second for <seconds> seconds` gets one
appended token at a time, and `Make <count> items` a thread of that many completed answers
(`koyo-js/koyo-agent-host/src/providers/fake-load.ts`).

## 2. What the harness had to be told first [measured]

Three things the test Koyo did on the agent desktop that a Koyo on a person's screen doesn't,
each of which the first measurements counted as Koyo's own:

- **The probe polled.** It read its command file ten times a second, which woke the app 92
  times a second with nothing open. It now waits on the folder through kqueue
  (`koyo-rs/koyo/src/browser/native/probe/commands.rs`): 2.2 wakeups a second.
- **The window drew nothing.** `AppKit` calls every window on the agent desktop not visible,
  GPUI starts no display link for one macOS calls covered, and gpui-fast's `displayLayer` only
  wakes the links a window has, so the probe's `tick`, which had the window's layer display,
  drew nothing since the fork's frame pacing changed. No chat was drawn, no frame was counted,
  and `probe shot` came back white. `tick` now stands in for the display: 60 times a second, on
  a display's cadence, it has each window drawn at once (`gpui_macos::FrameAtOnce`), which GPUI
  does only when anything in it changed (`probe/ticker.rs`).
- **The app napped.** An app whose windows are all covered goes into App Nap a while on, which
  held the ticks, and every timer of the app's, to about nine a second: a streaming chat drew 9
  to 15 frames a second there, at 60 on a fresh launch. The scenes hold the app out of App Nap
  (`probe awake on`, `NSProcessInfo`'s activity), as a person's Koyo on screen is never napped;
  `KOYO_PERF_AWAKE=off` lets it nap, to compare with runs made before.

`probe fps <ms>` counts the frames each window drew over a span, the longest gap between two,
the longest draw, and how many the ticks offered (`probe/frames.rs`).

## 3. Before and after [measured]

The debug build, 2026-12-04, one run of each on the owner's Mac with their work going on beside
it. Before is `main` at `0a64fdd1c` with the harness of section 2; after adds this document's
fixes (section 4).

| Scene | Before | After |
| --- | --- | --- |
| `floor` | app 2.5 wakeups/s, 0.0% | the same |
| `terminals` | daemon 463 wakeups/s, 1.5% of a core; app 1.9/s | daemon 6.0 wakeups/s, 0.4%; app 0.8/s |
| `pages` | app 379 + engine 267 = 646 wakeups/s, 4.3% | app 298 + engine 214 = 512 wakeups/s, 3.4%; napping, 677/s and 4.5% |
| `chats-idle`, 100 chats | app 1.7 + host 5.7 = 7.4 wakeups/s | the same: no chat code changed |
| `chats-idle`, 200 chats | app 1.7 + host 5.6 = 7.3 wakeups/s; the app 111 MB empty, 353 MB with 100 chats (2.4 MB a chat, the first one's own costs among them), 396 MB with 200 (0.43 MB a chat); the host 35 then 34 MB | the same |
| `chats-stream` | 59.0 frames a second (1,771 of 1,800 offered), longest gap 37 ms, longest draw 9 ms, no stall | 59.9 a second (1,801 of 1,804), longest gap 35 ms, longest draw 9 ms, no stall |

What the numbers leave out: one run each, and the machine's own load moves the wakeups of the
pages scene by a third between runs of the same build (512 to 677 a second, the browser's code
unchanged); a release build is cheaper on every row the app's own Rust is in.

## 4. Fixes [decided]

- **A terminal sleeps until it has something to do.** Each terminal's thread in the daemon woke
  four times a second for its timers, whatever there was: 100 idle terminals woke the daemon 463
  times a second. Now it sleeps until the soonest of what it has to do of its own accord
  (`koyo-termd/src/session/due.rs`): an agent's lease running out, the pause that ends a line of
  typing, the grace a closing program gets (and its kill again each 250 ms after), the screen
  kept 30 s after it changed, the status a bell's quiet or output going still says
  (`status::Tracker::next_change`), the preview read a moment after new output, and a lagging
  client looked at every 250 ms until it drains. A client whose connection closed is told to
  the session as it closes (`ClientGone`), as before. The daemon's version stays 6
  (`script/daemon-version keep`): a running daemon keeps its ticks until it next starts, and an
  update doesn't restart terminals for it.

## 5. What was found and left [measured] [open]

- **Idle chats cost nothing to speak of** and their memory grows by about 0.4 MB a chat once
  the first has been drawn; streaming out of sight costs the chat in front nothing measurable.
  The design in `docs/chat.md` 5.4 holds at 200 chats.
- **A hidden page still costs the app 3 to 4 wakeups a second.** Chromium's own threads in the
  app run a few dozen tasks a second in all with 100 pages hidden (a trace of every task,
  `--trace-startup=toplevel`), so the wakeups aren't Chromium's work: they follow the holder
  windows, which stay shown, ordered over their place, while their page is hidden. Ordered out,
  the app woke 72 times a second against 306 (100 static pages, with the harness before section
  2), but an evicted frame's surface is let go of only
  once its holder's compositor draws a frame without it, which an ordered-out holder never
  draws, so the GPU process kept 1.66 GB of surfaces for 100 hidden pages
  (`docs/native-pages.md` 5). Moving a hidden page's holder off every screen, shown, changed
  nothing (325 against 379 a second). What would let both be had is a change to Chromium, which
  this goal ruled out.

## 6. Where it lives

| Path | What |
| --- | --- |
| `.agents/skills/verify/bin/perf-scenes`, `perf-roles.py` | The scenes, and the sum per role |
| `koyo-rs/koyo/src/browser/native/probe/commands.rs` | The probe's commands, waited for through kqueue |
| `koyo-rs/koyo/src/browser/native/probe/ticker.rs` | `tick` at a display's cadence, `awake` |
| `koyo-rs/koyo/src/browser/native/probe/frames.rs` | `fps`, from GPUI's journal (`profiler` feature) |
| `koyo-js/koyo-agent-host/src/providers/fake-load.ts` | The fake's streams and filled threads |
| `koyo-rs/koyo-termd/src/session/due.rs` | When a terminal next has something to do |
