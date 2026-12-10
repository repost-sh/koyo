# Koyo hosts: one list of projects, and work that moves between machines

Specification, written 2026-12-07 on `schulzfel/remote-access`. Author of the vision: Felipe
Schulz. Drafted with Claude. Source of truth for where work runs; update it when a decision
changes.

`docs/cloud.md` (2026-12-08) replaces parts of this document for Linux servers, where every
worktree is its own container, and freezes Mac hosts; it names each part it replaces.

It builds on `docs/remote.md`, which says how hosts reach each other, and replaces these
parts of it: 6.1 (a host in every identity), 7.7 (agents on a host), 10.5 (the sidebar),
operation 2 of 7.2 (add a project by path on a host), and 6.9's line that a host's limits
never drive this Mac's account switch. It rests on Koyo's code read that day, on T3 Code read at its source, and on the harnesses' own documentation.

Status marks: `[decided]` (the owner's call), `[proposed]` (designed here, confirmed by
implementation), `[unverified]` (a fact the design leans on that nobody has tested yet).
Built so far: M0 to M9 (11). M0's answers are in 12, but for H7's Linux half and the rest of
12's list for M9, which wait on the owner's tokens for hosts (5.2). M10, the real-surface QA,
is to come.

---

## 0. Vision in one paragraph

A host is hardware the person has made available for development, and nothing they tend. A
project is a project, shown once, whatever machines hold it. A worktree is where a piece of
work lives, and at any moment it runs on one host: this Mac, another Mac, a Linux machine.
The person starts work on any host with one choice, and moves work that is under way to
another host and back with one command. Its commits, its uncommitted files and its chats go
with it, and the agent carries on the same conversation there. Nobody opens an SSH session,
clones a repository or types a path on a host.

---

## 1. Context

### 1.1 Koyo today (facts, 2026-12-07, at `bd5849ad1`)

Paths are under `koyo-rs/` unless they start with `koyo-js/`.

- **A worktree is a host and a path.** `WorktreeId { host, path }` (`koyo/src/place.rs:49`),
  and the module says the same folder on two hosts is two worktrees (`place.rs:1`). A
  project is its main checkout's `WorktreeId` (`koyo/src/model.rs:97`). Nothing gives a
  repository or a worktree an identity of its own.
- **The sidebar has one section per host** (`koyo/src/shell/spaces.rs:115`,
  `shell/sidebar/projects.rs:61`), and a project can be dragged only among its own host's
  (`shell/sidebar/reorder.rs:76`).
- **A project reaches a host by a typed path.** `AddProject(HostId)` opens a folder picker on
  this Mac and a dialog with a path field for any other host (`koyo/src/projects.rs:278`).
- **Each host's workspace service owns its projects and worktrees** (`koyo-workspaced`,
  `koyo-workspace-wire/src/protocol.rs:66`): JSON lines, twelve operations, a project named
  by its main checkout's path, kept in `<data>/workspace/projects.json`. It creates a
  worktree in a folder it picks (`koyo-workspaced/src/service.rs:153`) and removes one after
  saying what would be lost and which terminals stop (`service/removal.rs:16`). No operation
  carries bytes.
- **Git is run by `koyo-git`** through one wrapper (`koyo-git/src/command.rs:88`), hooks
  included. It has no snapshot of a working tree, no bundle and no transfer between
  repositories.
- **Chats live in the host's store.** One agent host per data folder, with
  `<data>/agents/chats.sqlite` (`koyo-js/koyo-agent-host/src/store/migrations.ts:2`). A
  thread belongs to a worktree only by its `cwd`, which `threads.update` can't change
  (`protocol/methods.ts:248`). No method exports, imports or moves a thread.
- **Claude's conversation is Claude's file.** The host mints the session id
  (`threads/actor.ts:335`), and resumes only when the SDK finds a turn for that id under the
  thread's `cwd` (`providers/claude/provider.ts:343`). The SDK files a transcript under the
  person's Claude folder by the `cwd` with every non-alphanumeric character turned into `-`.
  A thread whose transcript isn't found starts fresh, with "The earlier conversation wasn't
  available, so Claude starts this one fresh." (`providers/claude/session.ts:264`).
- **Items hold absolute paths.** Tool rows keep the path the agent wrote
  (`providers/claude/tools.ts:84`), and the app reads a file row as `cwd.join(path)`
  (`koyo/src/chat/marks.rs:121`).
- **The window remembers by host and path.** `<data>/window.json` keeps each checkout's tabs
  under `{host, project, checkout path}` (`koyo/src/shell/kept.rs:39`); spaces, drafts and
  project scripts are keyed the same way.
- **Any process of the person can reach another host** by `Connect { host, service }` on its
  own gateway's socket (`koyo-gateway-control/src/protocol.rs:1`), and the stream is then a
  pipe of unframed bytes (`koyo-gateway/src/forward.rs:1`). No daemon does today: every
  connection between hosts starts in a window.

### 1.2 T3 Code (facts, read at source 2026-12-07, `pingdotgg/t3code` `f78383ba52`)

- **One project across machines.** Each server derives a key from the repository's remote
  (lower-case `host/path`); the client groups every machine's copy under it
  (`packages/client-runtime/src/state/projectGrouping.ts`). A thread's row carries its
  machine's icon and name, and nothing else shows a machine.
- **A thread moves with its code** (`apps/server/src/peer/handoff/`). The source commits the
  whole working tree, untracked files included and ignored files left out, through a private
  index, and the staged state as a second commit. It sends a `git bundle` of what the remote
  lacks. The destination makes a new worktree, checks the files out and resets the index, so
  the changes show as uncommitted again. Every step has an undo.
- **The conversation is replayed, not resumed.** The destination starts a new provider
  session fed up to 2,000 imported messages and a prompt to continue.
- **The source stays, read-only**, with a link to where the thread went. Moving back is
  another move, into another thread and another worktree.
- **The project gets there by a clone** from the source's remote URL, with whatever git
  credentials the destination has.
- **What it leaves to the person:** linking machines in pairs with codes; git, the agents'
  CLIs and git credentials on every machine; ignored files; a 50 MiB cap on a move.

---

## 2. Decisions

**H1 [decided] Projects are projects.** The sidebar shows a project once, whatever hosts
hold it. Hosts have no sections, and no command adds a project to a host.

**H2 [decided] The worktree is the unit that moves, with all its chats.** Several chats and
terminals share a worktree's files, so a chat can't leave alone: the files would split in
two, or the chats left behind would point at files that went. The move waits until every
chat in the worktree is idle, and says which terminals it ends. Terminals are processes:
they end where they are, and each terminal tab gets a new shell on the other host. Browser
pages stay, since they belong to the window. Rejected: moving one thread, as T3 Code does,
where a thread and its worktree are nearly the same thing.

**H3 [decided] A main checkout never moves.** Every host that was given a project by a
person has its own. Work started in one moves as a worktree on its branch.

**H4 [decided] One worktree to the person, with one current host.** A host the worktree has
left keeps its checkout, parked and hidden. When the work returns to that host, the parked
checkout is brought forward to the state that arrives: its ignored files, dependencies and
build caches are still there, and only the git objects that changed cross the wire. Removing
the worktree removes it on every host. Rejected: a read-only copy at the source (a duplicate
in the sidebar, and a third worktree on the way back); deleting the source (it destroys the
ignored files, which don't travel). The costs, accepted: disk on hosts the work has left,
and chats that can't be read while their host is offline.

**H5 [decided] New Worktree has a host choice, and this Mac is the default.** Koyo doesn't
pick a host by itself. Later: an automatic pick by load, as a rule on top of the same
choice.

**H6 [decided] Small ignored files travel the first time a worktree arrives on a host.** A
short list, preselected, with a size limit, shown before the move (4.4). Without them the
first run on a new host fails for a reason the person can't see.

**H7 [decided] The agent's session resumes from its transcript, carried with the chat.**
Whether Claude Code resumes a transcript written under another path, on another machine and
system, is checked before anything is built (M0), and the answer picks one design. If it
resumes, the transcript travels and the conversation is the same one. If it doesn't, the chat
starts a new session on the destination, fed its history, as T3 Code does. Only the one that
the check picks is built. Under another path it resumes (12); under another home and system
it is `[unverified]` until M9 brings a sign-in to the Linux host (H14).

**H8 [proposed] Git objects travel over Koyo's own wire, never through the remote.** The
destination gets exactly the objects it lacks, by git's own negotiation, over a connection
between the two workspace services: it fetches from the source, which serves the fetch, since
a fetch negotiates the history the two have in common and a push only leaves out what the
destination's refs name (12). Why: a host then needs no forge credential
and no clone to receive work, a repository with no remote moves like any other, and there is
no size cap or missing base to refuse. Rejected: T3 Code's bundle of what the remote lacks,
which needs the destination to fetch the rest with credentials it may not have.

**H9 [proposed] The host that has the work runs the move.** The window asks and watches. The
source's workspace service connects to the destination through its own gateway, as any
process of the person may (1.1), and talks to both agent hosts. Why: a move outlives the
window that asked, the bytes go straight between the two hosts, and a phone can ask for one
later. Rejected: the window piping between two hosts.

**H10 [proposed] A project and a worktree each have an identity that isn't a place.** A
project is known by its repository's key (3.1) and a worktree by an id its first host mints
(3.2). Where each is, host and folder, is what the hosts report. `WorktreeId { host, path }`
stops being how the app names a checkout. Why: a worktree whose name changed with its host
would lose its tabs, its space and its drafts on every move, on every device.

**H11 [proposed] A project reaches a host with the first worktree that goes there.** The
host gets a repository of Koyo's own, with no checkout (3.3). Nothing asks for a folder.

**H12 [proposed] A move changes both hosts or neither.** Every step has an undo. A move cut
short is settled when the two hosts next talk: finished if the destination has it whole,
undone if not. A worktree is never current on two hosts, and never on none.

**H13 [decided] Enrolling a host installs git when it has none.** The enrolment script asks
the system's package manager, in the terminal where the person sees every prompt
(`docs/remote.md` D14). Why: everything here needs git on the host, a Linux server often has
none (the Linux host this was studied against has none), and the person shouldn't open a
session to install it. Where the script can't, for want of a package manager it knows or of
the rights, it says so and stops, as it does for any need it can't meet. A host's facts say
whether it has git, and a host without it can't take work (4.6); running Add Host again
repairs it, as it repairs anything else.

**H14 [decided] Each host is an extension of the Mac it was added from: it has that Mac's
harnesses, at that Mac's versions, with that Mac's skills and configuration, in copies Koyo
keeps for itself there.** The person never installs an agent, copies a skill or signs in on a
host. The owner, on learning that neither test machine had Claude Code: "harnesses must be kept
up to date too, skills, config, user tokens, all that must be synced"; and on 2026-12-08: "the
user should NOT have to manage harnesses on the hosts, that's Koyo's task, it has to have it's
own harnesses separated from anything the user already has on the target host", "we should only
have on the hosts what the user has on the main machine, keep in sync the versions with the main
machine too. hosts be the natural extension of the local machine, it should be a simple model,
not overengineered", the main machine being the Mac the host was added from ("yes, exactly"),
and the copies "separate, dedicated koyo, pinned to the main host". Its design is 5.2.

**H15 [decided] The Claude account in use is one choice for all the person's devices.**
Switching it in Koyo (the accounts panel at the sidebar's foot, and
auto-switch) switches it on every host of the pool. The owner: "i want to be able to change
the account on the hosts when i change it here on Koyo". Its design is 5.2.

---

## 3. The model [proposed]

### 3.1 Projects

- A project's **key** is its repository's remote, normalised: lower-case host and path, no
  credentials, no `.git`, the SSH and HTTPS forms giving the same key. The remote is
  `origin`, else the first in `git remote`'s order, its URL as git uses it (`insteadOf`
  rules applied). It is read when the service starts and when the repository's config
  changes. A repository with no remote gets a key its first host mints, kept with the
  project's record and carried by every move.
- Each host's workspace service keeps the key beside each project and reports it. The window
  groups every host's projects by key into one project.
- A project's name is the last part of its key's path, else its folder's name.
- What the window keeps per project (its order, its space, its scripts) is kept by key.

### 3.2 Worktrees

- A worktree has an **id**, minted by the workspace service that first lists it, and the
  same on every host that holds a copy. It is kept with the checkout, in Koyo's record of it
  in the checkout's own git folder (`koyo-worktree.json`), so a worktree that git moves keeps
  it, one removed takes it along, and two services that list one checkout (Koyo and Koyo Dev
  on one Mac) read one id. An arrival writes the id the move brings.
- A host holds a worktree as **current** or **parked**. The window shows only the current
  one. A parked copy is listed by no client and holds no chats and no terminals.
- Each copy carries the number of moves the worktree has made. While a move is being
  settled, the copy with the higher number is the current one.
- The current copy's record names the hosts that hold a parked copy. A move carries the
  list: the destination's is the source's with the source added and itself taken out, as a
  parked copy brought forward is current again. Removal (6.5) reads it.
- A main checkout is a worktree like any other, with an id of its own on its host, and is
  never parked.
- What the window keeps per worktree (its tabs, its drafts, its place in a space) is kept by
  id. What it kept before by host and path is carried over once, as the app launches: when a
  kept file still names a project or a worktree by a folder, as each file is read at launch,
  this Mac's own workspace service is asked for its projects, and for the worktrees of those
  the old file names; every entry naming this Mac is named by their keys and ids, and every
  entry naming another host is dropped. Each such file is written again in
  the new form, so it's never carried over twice. Another host can't be asked as the app
  launches, and only development builds wrote entries naming one: released Koyo wrote this
  Mac's folders alone.

### 3.3 A repository Koyo puts on a host

- When a worktree first reaches a host that has no repository with the project's key, the
  workspace service makes one in its data folder, bare, and records the project. The
  repository's remote URL is written into it, so a push from that host works once the host
  has credentials.
- Such a project has no main checkout on that host. Its worktrees are made in the host's
  worktrees folder, as today.
- A host can also hold a repository a person put there, with a main checkout. When a host
  has both for one key, a move uses the one with a main checkout.

---

## 4. A move [proposed]

### 4.1 What goes, what stays

| | |
|---|---|
| Goes | The branch and every commit the destination lacks |
| Goes | Uncommitted work: changed, staged and untracked files, staged ones still staged |
| Goes | Every chat of the worktree: its records, its attachments, the agent's transcript (H7) |
| Goes, first arrival only | The ignored files the person kept ticked (4.4) |
| Stays | Every other ignored file: dependencies, build output |
| Ends | The worktree's terminals and CLI chats; each tab gets a new one on the destination when it's next shown, and a CLI chat's resumes its conversation (5.1). A shell's new one keeps a name it was given, asked for or renamed to, and is named after the destination's shell when its name was made from the one it left (`zsh` on a Mac, `bash` in a server's container) |
| Stays in the window | Browser pages, the layout, drafts |

### 4.2 Asking

- The window asks the worktree's current host what a move to each other host would do: the
  chats still at work, the terminals that would stop, the ignored files offered (4.4), or
  why it can't be made (4.6).
- The person confirms in one sheet (6.2).

### 4.3 The sequence

1. **Wait.** While any chat of the worktree is at work, waits on the person, or has a task
   in the background, the move waits. The chats stay usable, and the person can cancel.
2. **Hold.** At the moment none is, the source's agent host holds the worktree's chats: no
   turn starts until the move ends. A message sent meanwhile is refused, not queued, and so
   are a new chat in the worktree and going back to an earlier message. The composers say so
   (6.3). A hold is the move's: the agent host keeps it through a restart of either
   service, and only the move's end releases it, so no turn starts on a copy about to be
   parked.
3. **Stop.** The worktree's terminals and CLI chats are closed, as removing a worktree
   closes them.
4. **Snapshot.** The source commits the working tree as it is, ignored files left out, on
   top of the branch's tip, through an index of its own, so the person's staging isn't
   touched. What is staged becomes a second commit when it differs from the tip. Both sit
   under a ref of the move. No program of the person's runs: every git command of a move that
   could start a hook or a file monitor, on both hosts, runs with hooks pointed at an empty
   folder, the hooks git's config defines turned off, and `core.fsmonitor` off (12).
5. **Send.** The destination fetches the tip and the two commits from the source, over the
   move's connection, into its repository, making that repository first if the host has
   none (3.3).
6. **Arrive.** The destination makes the worktree's checkout, or brings its parked one
   forward (4.5): the snapshot's files in the folder, the branch at the tip, the index at
   the staged commit, so every change shows as uncommitted again.
7. **Files.** On a first arrival, the ticked ignored files are written where they were, and
   never over a file that is there.
8. **Chats.** The source's workspace service takes each chat from its agent host and gives
   it to the destination's, with its attachments and its transcript. The destination files
   them under the checkout's folder there (5).
9. **Turn over.** The destination records the worktree as current. The source then parks its
   copy: the checkout stays as it was sent, its chats and their transcripts are deleted from
   that host, and the move's refs are removed on both.

A failure before step 9 undoes what was done on both hosts and releases the chats; the
destination's agent host forgets what it took in for the checkout's folder, as step 9 forgets
on the source. The
terminals that step 3 closed stay closed; a CLI chat's tab starts its CLI again where it is,
in its conversation. The source keeps the move's record until the
destination has answered, so a restart, a sleep or a lost connection is settled as H12 says.

### 4.4 Ignored files

- Offered: files git ignores in the worktree whose name is `.env`, starts with `.env.`, or
  is `.envrc` or `.dev.vars`, at any depth outside folders that are themselves ignored. Each
  at most 1 MB, at most 200 files, as T3 Code offers when it adds a project.
- They are ticked, and the person can untick any.
- Only on a first arrival: a host with a parked copy already has its own, and keeps them.

### 4.5 Coming back to a parked copy

- The parked checkout must hold exactly what left it. It is compared with the snapshot that
  was sent from it.
- When it does, it is brought forward: tracked and untracked files become the snapshot that
  arrives, the branch is set to the tip that arrives, and ignored files aren't touched.
- When it doesn't, the move stops before changing anything, and says so (4.6).

### 4.6 What stops a move

| When | The person reads |
|---|---|
| A main checkout | No **Move to** in its menu |
| The other host is offline | "Offline", beside its name in the menu |
| The other host's Koyo is behind | "Needs Koyo 1.9 or later", as the devices list says it; when the worktree's own host is the one behind, "mini needs Koyo 1.9 or later" |
| The other host has no git | "git isn't installed on buildbox.", beside its name in the menu |
| A merge, rebase or cherry-pick is under way | "Finish the merge in fix-login first." |
| The repository has submodules or Git LFS files | "Koyo can't move a worktree with submodules yet." / "…with Git LFS files yet." |
| On a first arrival, the host has that branch with commits this one lacks | "buildbox has commits on fix-login that this Mac doesn't." |
| On a first arrival, the host has that branch checked out | "buildbox has fix-login open in another worktree." |
| The parked copy changed | "buildbox's copy of fix-login changed after the work left it." **Discard Its Changes**, behind the confirmation Koyo shows before discarding |
| It failed part way | "Couldn't move fix-login to buildbox." and what git or the host said. **Try Again** |

---

## 5. Chats and their agents [proposed]

### 5.1 Chats on the move

- **A chat keeps its id.** The destination's store gets the thread and its runs, items and
  requests as they were, with `cwd` set to the checkout's folder there. The window's tabs,
  which name a chat by its id, stay where they are.
- **A chat remembers where it has lived.** A thread keeps the folders it has had as `cwd`. A
  file path in an item that is under one of them is read as the same file under the folder
  the thread lives in now, so the file rows of turns made elsewhere still open.
- **Claude's transcript** (if M0 picks it) is filed on the destination where the SDK looks
  for that session under the new `cwd`. The session id doesn't change. The transcript of a
  Claude Code chat in its own CLI travels the same way, and the new CLI resumes it.
- **The agent is told.** The first turn after a move carries a note the person doesn't see
  in the timeline as their own words: where the worktree was and is, by host, system and
  folder, that paths in earlier turns name the old folder, and which ignored files came
  along. Its wording is model-facing text and is tried against a real model before it is
  kept (it was, on Claude: the model used the new paths, edited the file under the new
  folder, and said which ignored files it expected). It goes with the first turn the person
  starts that isn't a command such as `/compact`; a chat moved twice before a turn is told
  once, from where its agent was last told, and one back where its agent was last told is
  told nothing. Subagents aren't told.
- **Other providers.** Antigravity, Gemini and OpenCode keep their conversations in files of
  their own that Koyo doesn't carry. Their chats move with what Koyo keeps, and their next
  turn starts a fresh session with the notice that says so today.
- **Rewinding files** to a point before a move isn't offered: Claude's file checkpoints stay
  on the host that made them.
- **Signing in.** A chat arrives on a host whose agent is installed, current and signed in,
  as 5.2 keeps every host.

### 5.2 Harnesses on every host (H14, H15)

The harnesses are the agents' command lines the agent host starts: Claude Code, Antigravity,
Gemini and OpenCode. What their own documentation says is recorded in 12 and 13.

- **A host's main machine.** Each host follows one Mac, its main machine: the device whose code
  it joined the pool with from its command line (`koyo remote join`, which Add Host's enrolment
  runs), which it records as it joins, a record of the pool's (below); joining so again, with
  another device's code, makes that device its main machine. Every other device follows none:
  it is a main machine, where the person keeps and runs their own harnesses, and Koyo installs
  and changes nothing. A device records its harnesses and files (below) while a host of the
  pool follows it, and only then, so the files of a machine about to become a host, which
  none follows, never leave it.
- **A host has its main machine's harnesses, at its versions.** Exactly the harnesses the main
  machine has, each at the version it has there, up or down, and no other. Koyo installs them
  in a folder of its own on the host (`<data>/harnesses/`), apart from anything the person
  already has there, with each harness's own installer at that version, run with that folder
  as its home so that all it writes lands there: Claude Code's `install.sh` and OpenCode's
  installer take a version. Two can't be kept at a version, so Koyo puts neither on a host:
  Antigravity's installer takes none, and Gemini updates itself unless its own settings say not
  to, with no variable for it. The window says so (8). The programs of a copy whose harness the main
  machine no longer has are removed; its configuration folder, where its chats' transcripts
  are, stays. A device a host follows records the version of each harness it has (below), a host of its
  own copies, and a device that is neither records none; a host runs the installers itself, unattended, one at a time, from its own
  gateway, and tries a failed one again later; its record of each it isn't at yet says it's
  installing, the ones waiting their turn too, or why it can't be: no client tells a host
  which programs to run (`docs/remote.md` 4), the host reads it from its main machine's
  records. A chat on the host whose copy isn't there says why from that record where its
  installer needs a program the host lacks, "Its installer needs tar, which buildbox doesn't
  have.", or failed, "Claude Code 2.1.3 didn't install on buildbox: it ended with exit status:
  1. Koyo tries again."; else it says the copy isn't there yet, or why Koyo doesn't put it
  there, as below. Add Server says nothing of the harnesses (`docs/cloud.md` 6.6). No agent's
  status on a host offers a command to run there, to install it or sign in to it. A chat on a
  host whose copy of Claude Code isn't there yet says so under "Claude Code isn't installed": "Koyo puts
  Claude Code here itself, at the version on the Mac this host was added from." `[proposed]`
  One whose copy of OpenCode isn't there yet says so under "OpenCode isn't installed": "Koyo
  puts OpenCode here itself, at the version on the Mac this host was added from."
  `[proposed]` One of Gemini CLI or Google Antigravity says why there is none, under "Gemini
  CLI isn't installed": "Koyo doesn't put Gemini CLI on hosts: it can't keep it from updating
  itself.", and under "Google Antigravity isn't installed": "Koyo doesn't put Google
  Antigravity on hosts: its installer can't install the version on the Mac this host was added
  from, only the latest." `[proposed]` A chat refused for it says so in full: "OpenCode isn't installed. Koyo puts it here itself, at the
  version on the Mac this host was added from: open the chat again once it's here.", "Gemini
  CLI isn't installed here. Koyo doesn't put it on hosts: it can't keep it from updating
  itself.", and Claude Code's and Google Antigravity's alike. `[proposed]`
- **Finding a harness.** One rule, in Rust (`koyo-daemon`), finds each harness and its
  version: on a host, Koyo's own copy and nothing else; on a main machine, Koyo's path
  setting, then the login `PATH`, then where the harness's own installer puts it. A version is
  read again once its executable changes. The gateway uses it in its
  own process; the agent host, which runs with remote access off too, asks `koyo harnesses`
  in its login environment, one ask of a harness at a time, and keeps the answer until the
  executable changes, or Koyo's path setting or the main machine the gateway keeps does, or, for
  a harness found nowhere, until a place it was looked for does.
- **What a harness started on a host is given.** Koyo's copies run with the person's own home
  (their git, their SSH keys, their projects), but each with a configuration and state folder of
  its own under Koyo's harness folder, named by the harness's own variables (`CLAUDE_CONFIG_DIR`;
  OpenCode's `OPENCODE_CONFIG_DIR` and `OPENCODE_DB`, where its sign-ins are), its own
  auto-update off (`DISABLE_AUTOUPDATER`, `OPENCODE_DISABLE_AUTOUPDATE`), and Koyo's folder of
  their programs first on the `PATH`. The gateway keeps this with whom the device follows, from
  the join until it leaves the pool or follows another, through its own stops and updates; the
  account's token (Tokens, below) it keeps apart, while it runs. The terminal daemon and the
  agent host give both to every process they start, so a chat and `claude` typed in a Koyo
  terminal on a host both run Koyo's copy; the agent host takes the copy's Claude folder at its
  own start, and starts again when whom the device follows changes. Nothing
  the person has on the host is read, changed or run by them.
- **What is synced: a fixed list per harness.** For Claude Code, under the person's Claude
  folder on the main machine, and under its copy's on a host: `CLAUDE.md`, `settings.json` (hooks are in it, and the plugins it enables, which
  Claude Code installs itself; Koyo's chats, which start it headless, ask it to install them
  before the chat starts), `skills/`, `agents/`, `commands/`, `output-styles/`, and the
  `mcpServers` of `~/.claude.json` alone, as the rest of that file is the machine's (account,
  trust given to folders, toggles). Never transcripts (they travel with a move, 5.1), history,
  caches (`plugins/` is one), backups, a stored login, Claude Code's own copies of an
  account's claude.ai skills (`skills/synced`), or `.git` folders and `.DS_Store` files. A
  skill that is a link to a folder elsewhere is carried as the files it leads to. For the others, their equivalents as their
  documentation names them: OpenCode's `~/.config/opencode/opencode.json` (or `.jsonc`),
  Antigravity's `~/.gemini/antigravity-cli/settings.json`
  and `~/.gemini/config/mcp_config.json`, Gemini's `~/.gemini/settings.json`. A device a host
  follows records all four harnesses' files; a host writes only Claude Code's and OpenCode's, the two
  it has copies of, into their folders.
- **One way, from the main machine.** A file added, changed or removed on a main machine
  reaches each host that follows it when the two are in touch, through the gateways, and
  replaces what that host's copies have. Nothing on a host reaches the main machine, which Koyo
  only reads: a file the copies change on a host stays there until the main machine's next
  change of it. Removals are remembered, so a removed skill doesn't come back. Two main
  machines in one pool never write each other's files, as each host follows its own.
- **The pool's records** carry all of it. Beside the pool, the gateways keep records any
  device may write: each synced file by the main machine it is on, harness and path (its
  contents' hash, or removed), which only a device a host follows records, the harness versions each
  main machine and host has, the main machine each host follows, the accounts with their
  tokens for hosts and their
  last usage reading, and the account in use. A record is signed by the device that wrote it
  and carries its time (a file's, its modification time). Two of one name are merged like the pool's entries, the later winning
  (ties broken by device), and a removal is a record too, so it holds; a device removed from
  the pool takes its records with it. A record goes only to devices that keep records (not a
  phone). A file's contents are fetched by their hash from the device that passed the record
  on, on a connection of their own between the two, several asked ahead, since a control frame
  holds 1 MiB at most; a record is held and passed on once its contents are there. Each
  device's gateway keeps the records in its folder, a file per kind. A followed device's watches
  the listed files on its machine, each by its own path and each listed folder whole, and
  records what changed there, reading again only the names a change touched, and the whole
  list only when a folder or a link on it came or went. A host's writes what its main machine
  changed, whole, into its copies' folders, splicing `mcpServers` into its Claude Code copy's
  `.claude.json` under Claude Code's own lock. The records are a
  change to the gateways' wire, so a gateway behind the pool takes none until it is brought
  up to date, as with any such change.
- **Tokens.** Claude Code makes a token for machines with no browser, `claude setup-token`:
  good for a year, minted through the same browser sign-in as `/login`, printed and not kept,
  and read from `CLAUDE_CODE_OAUTH_TOKEN`. Koyo keeps one per account in the pool's records:
  Settings → Accounts of a device with a window asks for it, with the command to run, and the
  accounts panel shows whether each account has one and until when. A chat on a host whose
  Claude Code has no token says so under "Sign in to Claude Code", with no command to run on
  the host: "Claude Code here runs on your Claude account's token for hosts. Give the account
  one in Settings → Accounts on a computer with Koyo's window." `[proposed]` A turn there whose
  token Claude refuses, as one past its year, fails saying: "Claude refused your Claude
  account's token for hosts, which Claude Code here runs on. Give the account a new one in
  Settings → Accounts on a computer with Koyo's window." `[proposed]` Koyo can't check
  which account a token is: it can read inference only, and Claude Code doesn't say. Each device's
  gateway decides what a process started on its machine is given, and keeps it in a file in
  its data folder (0600): on a main machine whose own Claude login is the account in use (this
  Mac, once it has switched), nothing, leaving the login to serve, as a token would take its
  place and it can't do all a login does; anywhere else that account's token, and on a host
  always, as Koyo's copy there has no login of its own. The device's terminal daemon and agent
  host read the file whenever they start a process and give what it says to the CLI, chats and
  terminals alike. Minting it is the person's act, once a year per account, on a device with a
  browser. It doesn't need the
  Keychain, which answers `docs/remote.md` 7.7's open point for a Mac host reached over SSH. A
  Mac's own rotating login (`koyo-accounts`) is never copied: two
  holders of one refresh token fight over it. OpenCode keeps its sign-ins in its SQLite
  database among its other data, and Antigravity in the system's keyring; whether and how they
  carry is `[unverified]` (12).
- **One account for every device** (H15). The accounts and which one is in use are the pool's,
  not one Mac's: any device with a window can switch, and the later switch wins. Auto-switch
  runs against the same choice, so work on a host moves to the other account with the work
  here; usage is the account's, whichever device spends it, so `docs/remote.md` 6.9's line that
  a host's limits never drive this Mac's switch goes. The device that reads an account's usage
  (from its own login, as `koyo-accounts` reads it) records the reading in the pool, so every
  device's panel says the same. A Mac with a window keeps switching its own Keychain login
  with the pool's choice, as it does today, when it holds that account's login. On a host,
  chats take the new account at their next turn: the agent host starts the CLI again with the
  new token. A Claude Code already running in a host's terminal keeps the account it started
  with, as a process's environment doesn't change; a terminal opened after the switch has the
  new one. A login the person keeps on a host is never used or switched: Koyo's copy there runs
  on the token, and each account's sign-in for hosts is its token. Rejected: each account's rotating login shared by
  the pool and refreshed by one device at a time, as two holders of one refresh token fight
  over it.
- **Config that names a place.** Hooks and MCP servers can name a home folder or a program the
  host doesn't have. Koyo doesn't rewrite a person's config in transit; what doesn't carry is
  a limit (8), found from the owner's own setup on a Linux host (12).

---

## 6. Screens and wording [proposed]

In the voice of the existing sidebar and sheets. Draft wording.

### 6.1 The sidebar

- One list of projects. No host headings, and no "Add Project on" a host.
- A worktree on this Mac reads as today. A worktree on another host carries that host's
  name after its branch, quieter than the branch.
- Where a host's section said it, the worktree's row says it: "Offline", "Reconnecting…".
  Its tabs stay, and say the same.
- A tab says it after its title, in the row's words, size and muted colour, wherever its title
  shows: on the top rail, down the sidebar, in a split's chips, in each of its panes' headers,
  and under the pointer while dragged ("New chat  Offline"). Short of room, the words give
  way before the title. Once the host is back they go. The tab switcher's cards say only the
  title. `[proposed]`
- A project with main checkouts on several hosts lists each, this Mac's first.
- A project no host of the pool can be reached for stays in the list with its worktrees, as
  the window last knew them.

| A worktree that | Reads |
|---|---|
| waits to move | "Moves to buildbox when its 2 chats finish" (one: "when its chat finishes"), no mark beside it, **Cancel** |
| is moving | "Moving to buildbox", a spinner turning beside it |
| couldn't move | "Couldn't move to buildbox", an X beside it, and 4.6's sentence. **Try Again** |

The row's line is a line of a checklist (`docs/cloud.md` 6.1): its words keep their place as its
mark comes, turns into another or goes, and what's under it starts under them.

### 6.2 Moving

- A worktree's menu has **Move to**: "This Mac" when the work is elsewhere, then **Cloud**
  with each Linux server by name (`docs/cloud.md` 6.4, which replaces the list of every host
  this said). A server that can't take it is dimmed, with why.
- The sheet:

| | |
|---|---|
| Title | "Move fix-login to buildbox?" |
| Until the host answers | "Checking what goes with it", a spinner turning beside it |
| Always | "Its commits, its uncommitted changes and its 2 chats go to buildbox. This Mac keeps a copy to come back to." |
| Chats at work | "It moves when its chats finish." (one: "when its chat finishes") |
| Terminals | "Its 2 terminals stop: dev, tests." |
| First arrival, with files to offer | "These files git ignores go too:" and the list, each with a tick |
| Buttons | **Move**, **Cancel** |

### 6.3 A chat while its worktree moves

- The composer is closed, and says "Moving to buildbox", a spinner turning beside it, as the
  worktree's row does.
- After the move the chat is where it was in the window, with everything said in it.

### 6.4 New Worktree

- One more row, **On**, with the pool's hosts: "This Mac" first and chosen. A host that is
  offline, behind or without git is dimmed, with why.
- The base is read on a host that has the project: this Mac when it does, else the first
  that does. When the chosen host isn't that one, the base's commits are sent to it first
  (H8), and its repository is made if it has none (3.3).

### 6.5 Removing a worktree

- The sheet opens at once and, until the host answers, says "Checking what deleting it
  loses", a spinner turning beside it, **Delete** off. Then it says what is lost as today, on
  the host the work is on.
- When other hosts hold parked copies: "Its copies on this Mac and mini go too." A host that
  is offline: "mini is offline. Its copy goes when it's back." Several: "mini and buildbox
  are offline. Their copies go when they're back."
- A worktree that waits to move or is moving isn't removed: "fix-login waits to move to
  buildbox. Cancel the move first." / "fix-login is moving to buildbox."

### 6.6 The phone

- The same model: one list of projects, each worktree with its host, parked copies never
  shown. The phone doesn't start a move in this scope.

---

## 7. What changes, and where [proposed]

| Where | What |
|---|---|
| `koyo-git` | A project's key from its remote. A snapshot of a working tree and its index as commits, with no hook. Sending objects to another repository through a pipe. Making and bringing forward a checkout from a snapshot. A bare repository with worktrees. |
| `koyo-workspace-wire`, `koyo-workspaced` | Projects with keys, worktrees with ids and current or parked. What a move would do; start, cancel and follow a move; arrive; the files of 4.4; the connection that carries git's pack. Removal on every host, remembered for hosts that are offline. Operation `projects.add` stays for this Mac's folder picker. A new protocol number. |
| `koyo-js/koyo-agent-host` | Hold and release a worktree's chats. Hand a chat over and take one in, in pieces as attachments travel. The folders a thread has lived in. The note for the agent. A new protocol number. |
| `koyo` (the app) | Identities (H10) through the model, the kept window, spaces, drafts and scripts. The sidebar as one list. **Move to** and its sheet. New Worktree's **On**. Removal's sheet. Paths in items read through a thread's folders. `AddProject(HostId)` for another host and its dialog go. |
| `koyo-host`'s enrolment | git installed when the host has none (H13): on Linux with the system's package manager (apt-get, dnf, zypper, pacman) through `sudo`, which the script answers yes to itself, in the terminal where the person answers what `sudo` asks; on a Mac the script says to run `xcode-select --install` at its screen and stops, as macOS installs git no other documented way. |
| `koyo-daemon`, `koyo harnesses` | One reader of the login environment, used by the gateway, the terminal daemon and the app. One rule for finding a harness and its version (on a host Koyo's copy, on a main machine the person's), which the agent host asks through `koyo harnesses`. |
| A host's facts | Whether the host has git, and its version, read at each `host.facts`; a host without it refuses to make a worktree or take an arrival. |
| The gateway | The pool's records beside the pool (5.2): the harnesses' files, their versions on each device, the accounts with their tokens and usage, the account in use; merged as the pool is, file contents fetched on a connection of their own; a new wire number. The main machine each host follows, a record it writes as it joins. On a device a host follows, watching the listed files and recording its harnesses; on a host, installing its main machine's harnesses at its versions in Koyo's own folder, writing its files there, and what a harness started there is given. |
| `koyo-accounts`, the accounts panel | The accounts and the one in use become the pool's records, with each account's token for hosts, which the panel asks for, and its usage reading; a switch, by hand or by auto-switch, writes the pool's choice (H15). |
| `koyo-js/koyo-agent-host`, the terminal daemon | What the gateway says a harness is given (the account's token, and on a host Koyo's copies first on the `PATH` with their own folders) in the environment of every agent and terminal they start, read at each start; a chat's CLI started again at its next turn after a switch; the agent host in the Claude folder given at its start, starting again when whom the device follows changes, a Claude chat's transcript there. |
| The phone | 6.6 |
| `docs/remote.md` | 6.1, 7.2, 7.7 and 10.5 rewritten to point here; 6.9's line on a host's limits goes; 12's limits brought up to date. |

Each daemon whose sources change has its version settled (`script/daemon-version`).

---

## 8. Limits

- A worktree on another host still lacks what needs files and git there: the Changes and
  Files panels, file rows that open, the details card's git actions (`docs/remote.md` 6.9).
  This is the largest gap left between a host and this Mac, and is not in this scope.
- The person's Claude tokens rest on every host of the pool, as their files do
  (`docs/remote.md` D6). A token lasts a year; minting it again is the person's act, in a
  browser.
- A token made for hosts can't do what needs a full sign-in: Remote Control and claude.ai's
  connectors. An API key or `apiKeyHelper` set on a host comes before it.
- A Claude Code running in a host's terminal keeps the account it started with until it starts
  again, and a Mac host's own Keychain login, used outside Koyo, isn't switched.
- Koyo can't check that a token pasted for an account is that account's.
- Removing an account from Koyo on one device leaves it in the pool's records for the others.
- A hook or MCP server whose config names a place or a program a host doesn't have doesn't work
  there; Koyo doesn't rewrite it. Koyo's own Antigravity status line names this Mac's Koyo, so
  on another device it doesn't show until every install puts a `koyo` command on the login
  `PATH` that finds its own data folder (not in this scope).
- Antigravity's installer takes no version, and Gemini CLI turns its own updates off only by a
  setting, with no variable for it, so Koyo can't keep either at the main machine's version and
  puts neither on a host. The window says so; a chat there can't use them, as a host runs Koyo's
  own copies alone (H14 holds for Claude Code and OpenCode alone). Gemini's fix is upstream: a
  variable that turns its updates off, as Claude Code's `DISABLE_AUTOUPDATER` does.
- OpenCode moves only its configuration and its database by variables of its own: its logs,
  state, cache and repositories stay in the host user's own XDG folders, and it reads `~/.claude`
  and `~/.agents` from the person's home. Giving the copy `XDG_*` would move every program's
  folders a host's terminal starts, git's included. The fix is upstream: a variable for
  OpenCode's own data, state and cache root.
- In a terminal on a host, a shell startup file of the person's that puts their own copy of a
  harness ahead on the `PATH` (Claude Code's installer offers to add `~/.local/bin`) runs theirs
  in place of Koyo's, as the shell reads it after Koyo has set the `PATH`. Chats are not
  affected. The fix is Koyo's shell integration putting its folder first again after the
  shell's startup files, as VS Code's does for its own variables (not in this scope).
- A host follows one Mac, the one it was added from. A skill or setting changed on a host is
  replaced by its main machine's next change of it and never reaches the main machine; a host
  added from a Mac that later leaves the pool keeps the harnesses and files it last had.
- A host enrolled before this, with no git, takes no work until Add Host is run on it again;
  a Mac needs `xcode-select --install` run at its screen first.
- Pushing or opening a pull request from a host needs that host's own git credentials.
- A move doesn't start while a chat works, and nothing moves a worktree by itself.
- Ignored files travel once, on a first arrival, and only the small ones offered. A change
  made to one on another host doesn't come back.
- A chat can't be read while the host it is on is offline.
- A worktree with submodules or Git LFS files can't be moved.
- A terminal's running program and its scrollback don't move.
- Chats of providers other than Claude start a fresh session after a move.
- Files can't be rewound to a point before a move.
- Parked copies take disk until the worktree is removed.
- An agent can't move a worktree: no tool offers it.

---

## 9. Testing [proposed]

- **`koyo-git`**, in Rust tests on repositories made for the test: a snapshot of changed,
  staged, untracked and ignored files arrives with the same `git status`; a parked copy is
  brought forward with its ignored files untouched; a changed parked copy is refused; a
  branch ahead on the destination is refused; every refusal leaves both repositories as they
  were.
- **Enrolment**, in `koyo-host`'s script tests with stand-in package managers: git installed
  with each, as root and through `sudo`; no package manager known, `sudo` refused and a Mac
  without developer tools each stop with their sentence; git present installs nothing. The
  service's facts with and without git, and its refusals.
- **Two hosts on one Mac**, as `docs/remote.md` 13: two data folders, each with its daemons.
  A move from one to the other and back, a move cut at each step of 4.3 and settled, a
  worktree removed with a parked copy, New Worktree on a host with no repository.
- **The agent host**: a chat handed over and taken in keeps its id, its items and its
  attachments; a held worktree starts no turn; a path under an earlier folder is read under
  the present one.
- **The app**: the one list from several hosts' projects, a worktree's row through the
  states of 6.1, the kept window carried over from host and path.
- **Harnesses**, on two hosts on one Mac with a fake installer and a home folder each, one
  following the other: each harness the main machine has is installed in Koyo's folder on the
  host at its version, up or down, and one it drops loses its programs; a device that joins
  from its command line records nothing of its own; a skill added, changed or removed on the
  main machine is so in the host's copies, a change made on the host never reaches it, and a
  removal made while the host was offline holds when it is back; the account in use's token reaches an agent and a terminal started
  on the other; a switch of account on one device reaches the other's next turn.
- **Real-surface QA**, on this Mac, a Mac host and a Linux host on a real tailnet, driven as
  a person. Every claim of section 10 is a row.

---

## 10. What a person can do when this is built

Each is a claim the QA matrix has a row for.

1. A project that two hosts hold shows once in the sidebar, with every worktree in it and
   each one's host beside it. No host has a section.
2. New Worktree on a host that never had the project makes it there with no SSH session, no
   clone and no path typed, and a chat in it works.
3. A worktree with changed, staged and untracked files moves from this Mac to a Linux host,
   and `git status` there reads as it did here.
4. Its chats arrive with it, and the agent answers a question about the conversation it had
   before the move.
5. The ticked ignored files are there after a first arrival, and dependencies and build
   output are not.
6. The worktree moves back, to its parked copy: the ignored files this Mac had are still
   there, the work done on the host is there, and the agent knows both halves of the
   conversation.
7. A worktree moves between two other hosts, asked from this Mac.
8. A move asked while a chat works waits, the chat stays usable, and the move starts when it
   finishes; **Cancel** keeps it here.
9. Each row of 4.6 stops a move with its sentence, and changes nothing.
10. A move cut short by a lost connection ends finished or undone, with the worktree on
    exactly one host.
11. Removing a worktree removes its parked copies, an offline host's when it is back.
12. After the app restarts, every tab is where it was, whatever host its worktree is on.
13. Add Host over SSH on a Linux machine with no git leaves it with git, and a worktree can
    be made there.
14. A host that never had Claude Code runs a chat in Claude Code, with no install and no
    sign-in made there by the person, and a Claude Code the person has on a host is neither
    used nor changed.
15. A skill added on this Mac is usable in a chat on a host, and one removed on this Mac is
    gone there.
16. A host has its main machine's harnesses at its versions: one whose version changes there
    is brought to it, up or down.
17. Switching the Claude account in Koyo on this Mac changes the account the next turn of a
    chat on a host runs with, and the usage panel says the same on both.

---

## 11. Order of work [proposed]

| # | What | Done when |
|---|---|---|
| M0 | The `[unverified]` facts (12), on this Mac and a Linux host | Each is answered, and H7 names the one design |
| M1 | Identities (H10): keys and ids in the workspace service, the app's model and what it keeps | Two data folders on one Mac holding one repository show one project, and the kept window survives |
| M2 | The sidebar as one list; hosts on rows; the dialog that asks for a path gone | Claim 1 |
| M3 | `koyo-git`: snapshot, send, arrive, bring forward, a repository with no checkout | Its tests in 9 |
| M4 | The move in the workspace service, without chats: ask, wait, the sequence, undo, settling | Two hosts on one Mac: a worktree's files go and come back |
| M5 | Chats on the move: hold, hand over, take in, the transcript or the history as M0 picked, paths, the note | Claims 4 and 6 on two hosts on one Mac |
| M6 | **Move to**, its sheet, the row's states; New Worktree's **On**; removal everywhere | Claims 2, 8, 9, 11 |
| M7 | Enrolment installs git (H13); a host's facts say whether it has it | Claim 13 |
| M8 | The phone | 6.6 |
| M9 | Harnesses on every host (H14) and one account for every device (H15): install and update, the synced files, the tokens, the pool's account | Claims 14 to 17 on two hosts on one Mac, and H7's Linux half (12) |
| M10 | Real-surface QA on the three machines; the documents of section 7 | Every claim of 10 passes |

---

## 12. Unverified, and the design leans on them

**Tested on 2026-12-07** (M0), on this Mac (git 2.54.0, Apple), `mini` (macOS 27, git 2.54.0,
Claude Code 2.1.337) and `vmi3823688` (Debian 13, git 2.47.3), with the Agent SDK the agent
host bundles (0.3.317). Evidence: `.artifacts/hosts/m0/`.

- **Claude Code resumes a transcript filed under another folder.** On `mini`, a session made in
  one folder, its transcript moved to the folder the SDK files another under, was found there by
  the SDK's own lookup (`getSessionMessages` with that folder), resumed with
  `resumeSessionAt` at its last turn, kept its session id, and the model answered from the
  earlier turn. The transcript grows in its new place. Under another home and another system
  (`mini` to `vmi3823688` and back) it is `[unverified]`: M0 installed Claude Code 2.1.337 on
  `vmi3823688`, but it has no sign-in there until M9 brings one (H14).
- **Git's own negotiation runs over a pipe.** With ssh as the pipe (`ext::`, a byte stream like a
  workspace connection), between git 2.54 and 2.47.3 and between two 2.54s: a push sent exactly
  the 9 objects the far repository lacked, and a fetch had exactly the 12 it lacked, by
  have/want. Over such a pipe git speaks protocol 0 unless the far end is given
  `GIT_PROTOCOL`; the negotiation is exact either way. A push leaves out only what the
  destination's refs hold that the source knows; a fetch negotiates the common history, so it
  is the destination that fetches from the source (H8).
- **A bare repository with worktrees in another folder** works with the workspace service as it
  is, on macOS and on Linux: added, listed with no main checkout, its branches read, a worktree
  made, inspected and removed. It names such a project after its folder, `app.git`, and its
  worktrees' folder too; 3.1 names it from its key.
- **A snapshot through a private index** leaves the person's index byte for byte and their
  `git status` as they were, on both systems, and leaves ignored files out. No hook runs only
  when hooks are pointed at an empty folder (`core.hooksPath`) for the git commands of a move:
  `update-ref` runs the person's `reference-transaction` hook otherwise, as a push runs
  `pre-push` and the receiving side `pre-receive`, `update` and `post-receive`. A hook defined in
  git's config (`hook.<name>.command`, git 2.54) runs wherever hooks are looked for, so each
  one the config names is turned off too (`hook.<name>.enabled`); the config is read once per
  operation, and a config that can't be read stops it. A file monitor the person configured
  (`core.fsmonitor`) ran in a snapshot's `ls-files`, `add` and `write-tree` and an arrival's
  `read-tree` and `update-index`, so it is turned off for them too. Clean and smudge filters
  still run, as they must for the files to be what a commit and a checkout make of them.
- **`ext::` hands its program no `GIT_PROTOCOL`** (git 2.54): the fetching side sets the
  protocol it asks for in the pipe program's environment, which passes it on to the source's
  `upload-pack`.

**Still `[unverified]`, for M9** (5.2), from the harnesses' own documentation
(`.artifacts/hosts/harness-docs.md`):

- One `setup-token` token used on several machines at once, and whether the usage and limits
  Koyo reads for an account count what it spends.
- Whether OpenCode's and Antigravity's sign-ins can be carried at all.
- The owner's own hooks and MCP servers on a Linux host.
- Each harness's installer run unattended on a Mac host and a Linux host, with its home in
  Koyo's folder, and each harness's variables for its own configuration folder.

---

## 13. Prior art read

| What | Where | Commit |
|---|---|---|
| Claude Code's documentation: authentication, `setup-token`, settings, the `~/.claude` folder, skills, plugins, MCP, setup | `code.claude.com/docs`, read 2026-12-07 | |
| OpenCode's, Antigravity's and Gemini CLI's documentation: install, config, sign-in | `opencode.ai/docs`, `antigravity.google`, `github.com/google-gemini/gemini-cli`, read 2026-12-07 | |
| T3 Code: thread handoff, project grouping, project clone, peer links, SSH environments | `pingdotgg/t3code`: `apps/server/src/peer/handoff/`, `packages/client-runtime/src/state/projectGrouping.ts`, `apps/server/src/project/`, `apps/server/src/peer/`, `packages/ssh/` | `f78383ba52` |
