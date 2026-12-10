# Koyo remote: hosts, the gateway and access over Tailscale

Specification, written 2026-12-06 on `main`. Author of the vision: Felipe Schulz. Drafted
with Claude. Source of truth for remote access; update it when a decision changes.

`docs/cloud.md` (2026-12-08) replaces parts of this document: the user Koyo runs as on a Linux
host (7.5, 8.4) and the Mac half of Add Host (8.5), which is frozen. Add Host is Add Server,
for Linux servers alone.

It rests on studies made that day: Koyo's own code, T3 Code and Orca read at their sources,
Tailscale's libraries read and built, Tailscale's admin side, a Linux port, and enrolment
over SSH. Every external fact carries its commit or the date it was read.

Status marks: `[decided]` (the owner's call), `[proposed]` (designed here, confirmed by
implementation), `[open]` (needs a call), `[unverified]` (a fact the design leans on that
nobody has tested yet). Nothing in this document is built.

---

## 0. Vision in one paragraph

Every machine that runs Koyo is a **host**: its daemons own the work (terminals, chats,
projects and worktrees), and one **gateway** daemon is the machine's only face on the
network. The gateway listens only on the Tailscale interface the machine already has, so
nothing of Koyo's is on the LAN or the internet. Tailscale is the network and nothing more:
Koyo doesn't sign in to it, set it up or ask it anything. Every window is a client of
hosts: the window on the same Mac, Koyo on another Mac, later the phone. A host can be a
Mac someone sits at, a Mac reached only over SSH, or a Linux machine with no display. The
person adds each device once, with a code, to one **pool** that all their devices share and
see. The first scope is a remote host's chats and terminals, shown in the local window.

---

## 1. Context and constraints

### 1.1 Koyo today (facts, 2026-12-06)

- Three local protocols, none on the network. App control: JSON lines over a Unix socket,
  typed operations, scopes, receipts (`koyo-app-control`). The terminal daemon `koyo-termd`:
  binary frames and CBOR, snapshots and catch-up. The agent host `koyo-agent-host` (Bun): JSON
  lines, resync by `sinceSeq`.
- Trust is the Unix user everywhere, and callers describe themselves.
- Terminals and chats outlive the window in their daemons. Projects, worktrees, files, git
  and language servers run inside the app process; control calls fail while the window is
  closed (`koyo-rs/koyo/src/control/exec/mod.rs:195`).
- Clients and daemons must be the same build: `koyo-rs/koyo-term/src/client.rs:434`
  (`this_build`), `koyo-rs/koyo-agent/src/agent_client.rs:181`.
- Nothing starts at login, and nothing holds off sleep. Daemons start when the app first
  needs them; the agent host exits after 10 idle minutes.
- The app is macOS only. CI builds on one self-hosted Mac.

### 1.2 T3 Code and Orca (facts, read at source 2026-12-06)

T3 Code at `pingdotgg/t3code` `d7cdf038`, Orca at `stablyai/orca` `54860279`.

- Both: one process per machine owns the work, every UI is its client, methods are typed
  with a permission each, streams resync by sequence number with a snapshot when the gap
  can't be replayed, a host is known by an id and not by an address.
- Both treat Tailscale as an address only and build their own pairing over it. T3 Code also
  shells out to the `tailscale` command, which is where most of its Tailscale bugs come
  from (the command missing from a GUI app's `PATH`, the App Store build, privacy prompts,
  certificate delays). Orca's desktop listens on every interface after the first network
  pairing, with no check of the source.
- Both install over SSH and take the SSH session as the authority to mint the first
  credential. Both start their server with `nohup`, which on a Mac dies with the session's
  rights (T3 Code #17936, Orca #25934 and #29476).
- Push notifications need a hosted relay in both.

### 1.3 Tailscale (facts, 2026-12-06)

`tailscale/tailscale` v1.106.3, docs read that day.

- Every device on a tailnet has addresses that stay with it: an IPv4 one in
  `100.64.0.0/10`, a range carriers use too, and an IPv6 one in `fd7a:115c:a1e0::/48`,
  which is Tailscale's own. They sit on one interface of the system, which any program can
  listen on and connect through.
- Traffic between two tailnet addresses is encrypted and authenticated by WireGuard, device
  to device. Tailscale decides which device holds an address; an address can pass to
  another device once the first is removed from the tailnet.
- A new tailnet's policy lets every device reach every device. Policies are written as
  `grants` since 2025-05-29.
- A blocked connection is dropped without an answer. The caller sees a timeout, never a
  refusal.
- A device's key expires after 180 days by default. Signed out, it is off the tailnet until
  someone signs it in again.
- On a Mac, Tailscale comes as an app (App Store or standalone) or as the `tailscaled`
  service. Whether the app variants stay connected with nobody logged in at the screen is
  `[unverified]`.
- Asking Tailscale who a caller is, or which devices exist, goes through its command or its
  local interface. The Mac app variants don't document either for other programs.
- An iPhone app can't list the tailnet's devices, can't tell whether Tailscale is connected,
  and can't open the Tailscale app (no URL scheme). Tailscale can't wake a phone.
- `tsnet` lets a program be a Tailscale device of its own. Built here with no C compiler: a
  stripped Go program over it is 21 to 22 MB. `tailscale-rs`, the Rust implementation, has
  no user identity and no iOS.

### 1.4 Non-negotiables

1. A host listens only on Tailscale's interface. Nothing of Koyo's listens on the LAN or
   the internet.
2. The daemons stay off the network. Only the gateway faces it.
3. Nothing a caller says about who it is is trusted. Who it is is the key it proves. What
   lets it in is the pool, and only an act of the person changes the pool: a code shown, an
   enrolment run, a device removed.
4. Tailscale is the person's. Koyo doesn't install it, sign in to it, configure it or ask
   it anything.
5. Koyo runs no hosted service for remote access.
6. One install per machine: one set of daemons, one key, one copy of the pool. A dev build
   is an install of its own, as its data folder is today.
7. Licences stay Apache-2.0 compatible.

---

## 2. Decisions

**D1 [decided] Every machine is a host, every window a client.** The local window reaches
its own host over Unix sockets as today; a remote window reaches it through the gateway.
Why: both prior arts converge on it, and Koyo's terminals and chats already live in daemons.
Rejected: mirroring a remote Koyo's window (two layouts coupled, a window that must stay
open).

**D2 [decided] Tailscale is the network and nothing more.** Koyo uses the Tailscale already
on each device, computer and phone alike. The gateway listens on the machine's tailnet
address and connects to other devices' tailnet addresses; that is all Koyo takes from
Tailscale. Signing in, key expiry, device approval and policies are Tailscale's and the
person's. Why: people who want this already run Tailscale, and everything Koyo would
otherwise own about it is trouble with no gain. Rejected: a Tailscale device of Koyo's own
inside each host, which was decided first and then dropped. It meant a sign-in per Koyo and
again every 180 days, a second device per Mac on the tailnet, an admin's steps for each
Koyo, and a 21 MB Go program in the repository; its one gain, Tailscale saying who calls,
the pool made unnecessary (D5). Also rejected: asking the system's Tailscale who calls or
which devices exist (undocumented on the Mac app variants, and the source of T3 Code's
bugs); `tailscale serve`.

**D3 [decided] The gateway is a Rust daemon like the others.** In the idiom of
`koyo-rs/koyo-daemon`, a subcommand of `koyo` (7.1). It needs nothing but sockets. Why: one
language, one build, the repository's own checks.

**D4 [decided] A device is its key.** Each Koyo makes a signing key, and both ends of every
connection prove theirs. Tailscale carries the connection and says nothing about who is on
it. Why a key when the tailnet is already private: a tailnet has other people's devices,
every app on a phone shares the phone's address, and an address can pass to another
machine.

**D5 [decided] One pool of the person's devices, joined by a code.** Every Koyo the person
joins together, computer or phone, is a member of one list, and every host holds a copy
(4). A member is admitted on every host, sees every host, and may add and remove members. A
device joins once, by presenting a one-time code a host shows: a phone scans it, a computer
has it typed in, an enrolment over SSH carries it (8). Why one pool and not a list per
host: a device admitted on one host already reaches the others through it, so asking per
host protects nothing and gives every device a different view. Rejected: a list of approved
devices per host; a prompt for devices found on the tailnet (it needs Tailscale to say
whose they are, D2); approval by a tailnet rule.

**D6 [decided] A machine in the pool brings everything that runs as the person on it.**
Agents included: an agent on a Mac in the pool can reach every host in it. The screen that
shows a code says so. Why: the gateway acts for the window, and anything running as the
same user can ask the gateway; a secret per window wouldn't change that while Koyo's tools
run commands.

**D7 [decided] The daemons keep their own protocols, changed for several devices.** The
gateway authenticates a connection and forwards it to one daemon's socket. The daemons
never learn which device calls (4). The first pass assumed the protocols could be forwarded
unchanged. They can't (6).

**D8 [decided] First scope: a remote host's chats and terminals.** With a small workspace
service on the host for projects and worktrees (7.2). Files, the editor, the changes view
and language servers on remote hosts come later. App control isn't offered to remote
callers: nothing in this scope uses it.

**D9 [decided] Hosts are Macs and headless Linux machines** (x86_64 and aarch64, glibc),
with Tailscale already running on them.

**D10 [decided] One install on a Mac: the app.** Enrolling a Mac over SSH puts Koyo.app on
it and runs it without a window. Opened at the screen later, it is the same copy. Rejected:
a separate headless copy, which gives one Mac two keys and two members of the pool.

**D11 [decided] A host can be enrolled over SSH with no access to its screen** (8).

**D12 [decided] No push relay.** The phone shows everything when opened and never alerts
while closed. Nothing here rules one out later.

**D13 [decided] Several devices on one host.** Chats and terminals are each one shared list
per worktree: closing one closes it on every device, and closing a chat that is working
asks first, as today. A terminal's size follows the device last typed on.

**D14 [decided] Enrolment is one script, run on the host by one `ssh -t` in a Koyo
terminal.** The system's `ssh`, so every prompt (password, one-time code, host key,
hardware key, Tailscale SSH check, `sudo`) appears as it is. Koyo answers none and keeps no
connection. The same script can be pasted into any shell on the host. Rejected: a
connection Koyo keeps and reuses for later steps (control sockets, framed answers, a repair
path of its own: a second way to reach a host); an SSH library (lags behind config, agents,
jump hosts and hardware keys; Orca's open bugs); a dialog that answers prompts for the
person (T3 Code locked an account by replaying a one-time code, #48347).

**D15 [decided] No QUIC and no TLS of Koyo's own.** It follows from D2 and D4: WireGuard
already encrypts between devices and keeps a connection across a change of network, and the
keys say who is on it.

---

## 3. Architecture

```
 phone ─┐                           ┌──────────────── a host ────────────────┐
        ├── tailnet (WireGuard) ──▶ │ gateway (on the machine's Tailscale)   │
 other  │                           │   ├─▶ terminal daemon                  │
 Koyo ──┘  (through its own         │   ├─▶ agent host                       │
            gateway)                │   └─▶ workspace service  (new)         │
 window on the host ── unix ───────▶│  (straight to each daemon, as today)   │
                                    └────────────────────────────────────────┘
```

- A client opens one connection per daemon it talks to, as it does locally. The gateway
  checks its key and forwards bytes both ways.
- A Koyo that connects out does so through its own gateway, which holds its key.
- Every device shows the same hosts: the pool's (4).
- A host is known by its key. Its tailnet address is where it is found, and may change.

---

## 4. Identity and the pool [proposed]

**A device is its key** (D4): a signing key each Koyo makes when remote access is first
turned on. A computer's sits in the gateway's folder, readable by its user alone; a phone's
in the system's key store. A device's name is a label it gives itself: shown, never
trusted.

**The pool** is the list of the person's Koyo devices: computers, which are hosts, and
phones. It is two sets of keys that only grow, the devices added and the devices removed; a
member is one added and not removed. Every host holds a copy.

- **Merging.** Two gateways that admit each other merge their copies when they connect,
  whichever called: each takes the union of both sets. A gateway keeps a connection to
  every host of the pool that is online (5.3) and sends a change as it happens, so hosts
  that are on agree at once and with nobody acting. Two hosts that can't reach each other
  agree through a third.
- **Where a member is.** An entry carries the member's name and its tailnet address as last
  seen, signed by that member's key: any member passes an entry on, only the device itself
  makes one. A member whose address changed says so by connecting, and its latest wins.
  An entry naming an address off the tailnet is refused.
- **A Koyo with remote access on and nothing joined is a pool of one.** Joining puts two
  pools together: the members of each are members of both.
- **A phone holds no copy to merge.** It reads the pool from the host it is connected
  to, what it changes goes through that host, and it keeps the last list it read to know
  where to connect.

**Who is admitted**, on every host alike.

| Caller | Result |
|---|---|
| A member: it proves a key that is in the pool | Admitted; a code it presents must work, and is spent |
| Anyone else, presenting a code this host showed | Joins the pool |
| Anyone else | Told it is not in the pool, and nothing more |

Reaching the port grants nothing: on a default tailnet every device of everyone in it
reaches the port.

**Joining**, once for the whole pool, is always the same act: a device presents a code to
the host that showed it (D5).

- A code is the host's tailnet address and a one-time secret. It works once and for a
  short time: a few minutes when shown, the length of the enrolment when one carries it.
  A machine gets three wrong tries at it, and a hundred from all machines together end it.
- A code admits one device once: one that joins the pool with it, or a member that presents
  it, as a host added again does (8.2). Either way it is spent, and presented again it is
  refused.
- The host knows each code it showed by an id of its own, drawn at random, which never says
  the secret. While a code's lifetime lasts, the host's feed (10.1) says the device it admitted
  by that id, and whether it joined with it or was a member already. So the Mac that ran an
  enrolment knows the host it added, whether it just joined or was in the pool before
  (`docs/cloud.md` 6.6).
- A host shows one when the person asks: in its window, or in a terminal (10.1, 10.4).
- A phone scans it. On a computer the person types it. An enrolment over SSH carries one of
  the enrolling Mac's, and the new host joins with it (8.3).
- Showing a code is the person's act, so there is no prompt, and Koyo looks for nothing on
  the tailnet.
- Koyo doesn't know whose device joins. The code is the only gate.

**Removing**, once for the whole pool, from any member or with a host's own command (10.4).
A removed device is removed for good: its key is never admitted again, and to come back it
joins anew under a new key. That is what lets copies merge with no clocks and no versions,
and what keeps a removed device from adding itself back. Each host closes the device's
connections when it hears. A removed host, when it hears, turns remote access off; Koyo
stays installed on it. Turned on again, it has a new key and is a pool of one.

**What a member may do.** What the person may: it is the person, on another device. Nothing
is barred by who calls, since a member has a shell on every host anyway. Two things Koyo's
client never does to a remote host, by its design and not by a check: stop its daemons
(6.8), and say which programs it runs (6.5).

**Every device is the person.** The daemons see one actor for the person, `human`, as today
(`koyo-rs/koyo-termd/src/connection.rs:246`). Only the gateway knows devices: to admit
them, list them and remove them. Rejected: an actor per device (a line of identity before
every protocol and a rule per method, to say which of one person's devices typed).

**A pool is meant for one person.** Every member acts as the person on every host (D6).
Nothing but the code decides who joins, so a code goes only to a device of one's own.

---

## 5. The gateway [proposed]

### 5.1 Process

- One per install and user, a Rust daemon in the idiom of `koyo-rs/koyo-daemon` (D3): a
  folder, a lock, a socket for local callers, a log. It holds the device's key and its copy
  of the pool and of the pool's records. It runs whenever remote access is on, whether or
  not the app does (7.4).
- **Its folder** holds, each file saved whole and readable by its user alone: the device's
  key (`device.key`), its copy of the pool (`pool.json`), its settings (`settings.json`), the
  pool's records (`records/`, a file per kind, 5.3), and the contents those records name, a
  file each named by its SHA-256 in hex, in `contents/`. Contents no record names are deleted when the
  last record naming them goes, and anything else in `contents/`, a fetch cut short among
  them, when the gateway starts.
- Local callers reach it over its Unix socket. The app turns remote access on and off,
  shows codes and works the pool through it. A local caller writes, reads and follows the
  pool's records through it, and reads their contents. To reach a service on another host,
  a client opens a connection to this socket, names the host and the service, and from then
  on speaks that service's protocol: the gateway carries it over the tailnet. So every other
  client stays a client of Unix sockets.
- Between two computers, both ends of a connection are this program. Only the phone speaks
  the gateway's wire itself (11).

### 5.2 The network

- **Tailscale's interface** is the one that carries an address in Tailscale's own IPv6
  range (1.3). The gateway finds it among the system's interfaces and asks Tailscale
  nothing (D2). Tested on macOS 27 with the standalone app and with `tailscaled`; the App
  Store app and Linux are `[unverified]`.
- **Listening.** On that interface only, on one TCP port: bound to its addresses and to
  the interface itself (`SO_BINDTODEVICE` on Linux, `IP_BOUND_IF` on macOS), and a caller
  whose source isn't a tailnet address is dropped. Tested on macOS 27: a neighbour on the
  LAN, with the tailnet address routed at the Mac's LAN address, reaches nothing; on Linux
  it is `[unverified]`. Whatever does reach it still needs a key in the pool or a code.
- **The port** is 6278 `[proposed]`. An install can be given another, as a dev build is
  (non-negotiable 6), so a member's address in the pool is always an address and a port,
  and a code carries both.
- **No Tailscale, no listener.** The gateway follows the system's interfaces: it listens
  when Tailscale's appears, stops when it goes, and moves when its address changes. Without
  it, Koyo says "Tailscale isn't running on this Mac."
- **Connecting out.** Plain TCP to a member's tailnet address, with a deadline. Tailscale
  routes and encrypts it.
- **A peer that vanished** can go unnoticed by TCP for a long time. The gateway's own
  heartbeat notices (5.3).
- **What Koyo can't see.** Whether Tailscale is signed in, when its key expires, what the
  policy allows. A host whose Tailscale is down looks like one that is switched off.

### 5.3 The wire

- A caller connects to the gateway's port and says hello: the wire's number (5.5), its
  key, and what the connection is for. Each side sends a challenge and signs the other's,
  so the host knows the caller's key and the caller knows it reached the member it meant,
  not another machine at that address. A caller that is not in the pool is told so and gets
  nothing more, except to present a code (4).
- **One control connection per pair**, kept open while the two are in touch. It carries
  what the gateways say to each other: the pool's merge and its changes, the pool's records
  and their changes, a request to update (7.6), and a heartbeat both ways. A phone reads and
  changes the pool over it. A frame holds 1 MiB at most.
- **The caller's hello says whether it keeps the pool's records**: a gateway does, a phone
  doesn't. Records go on a control connection only when its caller keeps them: a phone is
  sent none, the account tokens among them included, and a gateway lets go any that come on
  a connection whose caller keeps none, so it never fetches contents from a phone either. The
  host keeps them: only a gateway answers a call.
- **The pool's records** (`docs/hosts.md` 5.2) are what any member writes for the others:
  a key, a kind and a name, holding a value of at most 4 KiB, contents named by their
  SHA-256 and size, or nothing, as a removal; with the time and the device that wrote it,
  signed by that device's key. A gateway refuses a record whose device isn't a member or
  whose signature fails. Per key the later time wins, ties broken by device and then by
  value, so every gateway settles on the same record whichever order it heard them in.
  Each side of a connection whose caller keeps them sends the whole set after the pool when
  the connection opens, 128 records a message, then each record it takes, on every such
  connection but the one it came on. A device removed takes its records with it: every
  gateway drops them as it hears of the removal, and its keys are unsaid until another
  member writes them. The gateway stamps a record written on its socket later than the one
  it holds for that key, so a local write wins, and a write that holds the value already held
  changes nothing.
- **One contents connection per fetch**, between gateways on the same wire number. A record
  naming contents this gateway lacks waits, neither held nor passed on, until they are
  fetched from a member that sent it; so any gateway holding the record holds its contents.
  The caller asks for contents by hash, up to 16 ahead of the answers, which come in the order
  asked; the host answers that it has them, with their size, in pieces of 512 KiB, or that it
  lacks them. The caller checks the
  hash before it keeps them, and drops the connection on contents that don't match it.
- **One service connection per daemon connection.** Its hello names the service
  (terminals, chats, workspace); the gateway opens that service's socket and from then on
  forwards bytes both ways. It knows none of the services' protocols and tells them nothing
  about the caller (4).
- Backpressure carries end to end: the gateway reads from a daemon only as fast as the
  caller takes it, so the daemons' own limits (4 MiB for a terminal client, 32 MiB for a
  chat client) measure the caller and not the gateway.
- A peer that misses the heartbeat has its service connections closed; the phone's
  suspension is the normal case.
- A connection lost changes nothing on the host: its chats and terminals run on.

### 5.4 Hosts and where they are

- The hosts a device shows are the pool's (4), the same on every device. A host is online
  when the control connection to it is up. A phone has the list from the host it is
  connected to.
- Nothing is searched for on the tailnet. A device learns of another only through the pool.

### 5.5 Versions

- Each protocol has one number: the gateway's wire, the terminal daemon's, the agent
  host's, the workspace service's. It changes when what's on the wire changes, and it
  replaces equality of builds (6.7). Two sides work together when their numbers match.
- A hello carries the number and the release it came with. When two numbers differ, the
  side that is behind names what it needs, "Needs Koyo 1.9 or later", and Koyo offers to
  update it (7.6). No ranges and no lists of capabilities.
- The gateway's hello and its request to update keep their form across numbers, so a side
  that is behind can always be told, and updated. The gateway's wire is 2 since the pool's
  records, the hello's word on keeping them and the contents connection came; a gateway on 1
  has no control connection with one on 2, shows it behind, and is updated as for any change
  of number.

---

## 6. What changes in the daemons and their clients

Paths: `app/` is `koyo-rs/koyo/src/`, `host/` is `koyo-js/koyo-agent-host/src/`; the rest
are under `koyo-rs/`. Each item says what assumes one machine, one build or one client
today, where, and what it needs.

### 6.1 A host in every identity

Built as `docs/hosts.md` says (H10, 3): each host's workspace service lists its projects with a
key, the repository's remote normalised, and its worktrees with an id kept in the checkout's
own git folder, the same on every host that holds a copy. The window groups every host's
projects by key into one project. It keeps a project's order, space and scripts by its key,
and a worktree's tabs, drafts and place in a space by its id. Each host has its own client of
each daemon and its own providers' status, as before.

### 6.2 Who calls: unchanged

- **The terminal daemon accepts any connection of the same user** (`koyo-termd/src/listen.rs:105`,
  `koyo-termd/src/claim.rs:85`) and takes the actor from the client's own word
  (`koyo-termd/src/connection.rs:246`). **The agent host checks nothing**; `client.kind` is
  validated and ignored (`host/server/server.ts:24`, `host/protocol/methods.ts:152`). Kept:
  the gateway is one more process of the same user, and a device it admits is the person
  (4).
- `Auth::Token` and `mcp.token` are declared and never read
  (`koyo-term-control/src/protocol.rs:84`, `koyo-term-control/src/paths.rs:86`). Remote
  access doesn't use them.
- **Any client may stop a daemon** (`koyo-termd/src/server.rs:151`, `host/host.ts:40`). Kept;
  Koyo's client never asks it of a remote host (6.8).

### 6.3 Several devices at once

- **A chat's tab is one flag for the whole host**, and clearing it stops the chat
  (`host/threads/actor.ts:257`, `host/threads/state.ts:177`, `app/chat/tabs.rs:127`). The
  host's test holds it to that (`koyo-js/koyo-agent-host/test/tab.test.ts:23`). Kept (D13):
  closing a chat closes it everywhere. Needs: every device's tabs follow the flag, so a
  chat closed on one closes on the others.
- **One window decides a CLI chat is gone**: `app/chat/tabs.rs:152`,
  `app/terminals/gone.rs:25`, `app/terminals/restore.rs:189`. With one shared list its
  decision closes the chat everywhere. Needs: a window decides only from the host's current
  list of terminals, never from one it is still catching up on.
- **Closing a terminal's tab closes it for every client** (`app/terminals/stop.rs:80`,
  `app/terminals/watch.rs:56`). Kept (D13).
- **A terminal takes the smallest size among attached clients**
  (`koyo-termd/src/session/stream.rs:289`); a phone would shrink the Mac's. Needs: the size
  of the client last typed on (D13), which the daemon tells by connection.
- **The theme is the daemon's, last writer wins** (`koyo-termd/src/server.rs:88`). Needs: to
  follow the same client as the size.
- **"Stop everything" on quit stops every device's work** (`app/quitting.rs:128`). Kept for
  the machine it's said on, and it says when other clients are connected. Quitting a client
  only lets go of remote hosts.
- **Every client posts a notification** (`app/chat/notify.rs:13`): duplicates across
  devices. `[open]`
- **Unread is one mark per chat** (`host/threads/actor.ts:283`). Kept: one person.

### 6.4 Attachments

- **They travel as a file name in the host's own folder**, which the app writes straight
  to (`host/threads/attachments.ts:21`, `app/chat/attachments.rs:54`). A remote send with an
  image fails. Needs: upload to the host when the message is sent, in pieces (a protocol
  line holds 8 MiB, `host/protocol/wire.ts:16`). Until then an attachment stays with its
  draft, on the client. The local window sends the same way.
- **The timeline draws them from the local folder** (`app/chat/rows.rs:232`). Needs: read
  back from the host.
- **The sweep keeps what the app's own drafts file names** (`host/daemon/folder.ts:14`,
  `app/chat/drafts.rs:57`). Needs: that rule of the sweep goes. With uploads at send the
  host keeps no draft's files.
- **A terminal's pasted image is saved on the client and its path typed in**
  (`koyo-term/src/paste.rs:56`). On a remote terminal that path means nothing. `[open]`

### 6.5 The host's own settings

- **The client sends one record on connect, last writer wins**, with paths of its own
  machine that the host then runs: the agents' programs and the `koyo` executable
  (`app/chat/host.rs:44`, `host/threads/threads.ts:306`, `host/providers/claude/options.ts:102`).
  From a remote client that is running a program of the caller's choosing.
- **A host no app has spoken to has none**, and refuses CLI chats with "Open Koyo"
  (`host/providers/provider.ts:130`, `host/cli/chats.ts:60`).
- Needs: the host owns what is the machine's (program paths, its own `koyo`, its data
  folder, its shell); the person's preferences (default mode, progress, instructions, model
  and effort for a CLI) may come from any member.
- **Things only the host can compute are computed on the client today**: the command of a
  CLI chat (`app/cli_chat.rs:38`), `cli.launch` and `cli.setup`
  (`host/protocol/cli.ts:88`, `app/chat/host.rs:83`), a terminal's shell name and a script's
  shell (`app/terminals.rs:235`, `app/terminals/open.rs:66`), the worktrees folder
  (`app/settings.rs:257`). Needs: the request names what is wanted, the host builds it.
- **What terminals inherit** is what the Dock gave the app (`koyo-termd/src/session/pty.rs:184`).
  A daemon a service manager starts has a bare `PATH`. Needs: the login shell's
  environment, as the agent host already takes (`host/providers/shared/environment.ts:20`).

### 6.6 Reads that go through the connection

- Terminal activity, commands and screenshots are read from the daemon's folder
  (`app/terminals/panel.rs:155`). Needs: requests for them.
- The registry is read from disk at restore (`koyo-term-control/src/paths.rs:61`,
  `app/terminals/restore.rs:82`).
- Daemon logs are local files, and errors point at a local path
  (`koyo-daemon/src/lib.rs:136`). Needs: the host offers its diagnostics.

### 6.7 Versions and catch-up

- **The terminal protocol is one integer** (`koyo-term-control/src/protocol.rs:18`), and a
  client takes only its own build's daemon: same `DAEMON_VERSION`, same Ghostty commit, same
  snapshot format (`koyo-term/src/client.rs:434`). A snapshot is the engine's own encoding
  (`koyo-term-engine/src/engine.rs:131`).
- **The agent host takes only its own `HOST_VERSION`**; another may only shut it down
  (`host/server/client.ts:34`, `koyo-agent/src/agent_client.rs:181`).
- Needs: one number per protocol for what's on the wire, the snapshot's encoding included,
  in place of equality of builds (5.5).
- **The remedy for a mismatch is "Restart terminals"**, which assumes the client carries
  the daemon. On a remote host it would end the programs and start the same daemon again.
  Needs: the remedy is to update the side that is behind (7.6).

### 6.8 Clients that only connect

- **Every client is typed to a Unix socket and may start the daemon**:
  `koyo-daemon/src/lib.rs:72` (`connect_or_start`), `koyo-term-control/src/client.rs:72`,
  `koyo-agent/src/client.rs:128`. Stopping signals the pid in the lock file
  (`koyo-daemon/src/lib.rs:159`). Needs: for a remote host, a client that connects to
  the local gateway's socket (5.1) and never starts or stops a daemon.
- **The terminal view reattaches with no offset** (`koyo-term/src/view/link.rs:351`), a
  whole snapshot each time, and has no offline state. Needs: reattach from where it was,
  and a state for a host that isn't there.
- **Slow links.** Writes block with no time limit (`koyo-term-control/src/client.rs:179`);
  a paste can hold drawing up to 30 s (`koyo-term/src/vt.rs:351`); handshakes allow 10 s
  and 5 s (`koyo-term-control/src/client.rs:101`, `koyo-termd/src/connection.rs:171`).
- The chat model already survives a lost connection (`app/chat/connection.rs:48`).

### 6.9 What a remote chat or terminal doesn't have in the first scope

They need files and git on the host, which come later (D8):

- Links to files, in chats and terminals, and the "files changed" rows
  (`app/chat/rows.rs:284`, `app/chat/marks.rs:147`, `koyo-term/src/links.rs:128`).
- The chat details card's branch, push, pull, pull request, commit, Open In and Reveal in
  Finder (`app/chat/view/details.rs:67`, `app/chat/view/details/git_actions.rs:15`).
- The Changes and Files panels and their totals, editor tabs, language servers.
- Saving a plan into the chat's folder (`app/chat/composer/asked.rs:209`).
- Koyo's tools for an agent beyond the terminal ones (7.7).

---

## 7. The headless host [proposed]

### 7.1 The binary

- Today the daemons are subcommands of the app (`app/main.rs:307`), which links GPUI and
  AppKit. A host needs `koyo` without them: `termd`, `mcp`, `cli-chat`, the workspace
  service, the gateway, `remote` (10.4).
- On a Mac it is the app's own executable run without a window (D10). On Linux it is its
  own artifact.
- What must leave the app crate for it: `app/cli_chat.rs`, `app/chat/cli.rs`, three
  functions of `app/chat/host.rs` (`:122`), and a GPUI-free core of `app/blocking.rs` and
  `app/logs/`. The hygiene rule for `Blocking` names the app crate
  (`koyo-hygiene/src/shipped.rs:14`) and grows a crate.
- Its path is written into other programs' files (agents' hooks, MCP commands, the
  terminal registry), so it sits at a path that doesn't change across versions.

### 7.2 The workspace service

What the window's flows call today, offered by the host:

| # | Operation | Replaces |
|---|---|---|
| 1 | List projects | `app/settings.rs:133` |
| 2 | Add a project by path, for this Mac's folder picker: another host is given a project by a move or New Worktree (`docs/hosts.md` 3.3, 6.4) | `app/projects.rs:373` |
| 3 | Remove a project | `app/projects.rs:464` |
| 4 | List a project's worktrees: path, head, main | `app/projects.rs:197` |
| 5 | Follow changes to that list | `app/shell.rs:173`, `app/right_panel.rs:250` |
| 6 | List branches, the default base and the prefix | `app/new_worktree/create.rs:28` |
| 7 | Create a worktree; the host picks the folder | `app/new_worktree/create.rs:68` |
| 8 | Say what removing a worktree would lose, and what runs in it | `app/delete_worktree/removal.rs:16` |
| 9 | Remove a worktree: stop what runs in it and remove, in one step | `app/delete_worktree/removal.rs:16` |
| 10 | The host's facts: home folder, shell, data folder | — |

- The terminal daemon's registry can't stand in: it lists only worktrees that have
  terminals (`koyo-termd/src/registry.rs:113`).
- It uses `koyo-git`, which builds on Linux as it is. It doesn't use `koyo-project`, whose
  watcher depends on FSEvents' history and can't simply be ported.
- The local window uses the same service for its own host, so there is one path.
- The folder worktrees are made in is the host's own setting, kept by this service and
  told with the host's facts; setting it is an eleventh operation, for that host's Settings.

### 7.3 The Linux port

Read at source and in the Linux dependency trees; not built, as no Linux target is
installed.

| Part | Builds as is | What stops it |
|---|---|---|
| `koyo-daemon`, `koyo-term-control`, `koyo-app-control`, `koyo-git`, `koyo-agent`, `koyo-term-mcp` | Yes | — |
| `koyo-term-engine` | Yes, once Zig runs there | `script/zig` fetches only the macOS Zig |
| `koyo-termd` | No | `getpeereid` doesn't exist on Linux (`koyo-termd/src/claim.rs:91`); `SO_PEERCRED` does |
| `koyo-agent-host` | No | Its lock loads a macOS library and assumes macOS's errno (`host/daemon/lock.ts:26`); `script/bun` and `script/agent-host` build for macOS only |
| `koyo-project` | No | FSEvents; not needed (7.2) |
| `koyo-accounts` | Yes, and does nothing useful | The Keychain; left out of a host |
| The gateway (new) | Written for both | Finding Tailscale's interface, tying the listener to it and following its changes differ per system (5.2) |

Beyond compiling:

- **Bash gets no shell integration**, a choice made for macOS's bash 3.2
  (`koyo-termd/src/session/integration.rs:4`). Bash is the default on most Linux hosts, where
  terminal status would guess from output. Needs: decide by bash's version.
- **The default shell is `/bin/zsh`** when `$SHELL` is unset
  (`koyo-termd/src/session/pty.rs:177`). Needs: the user's own, from the system.
- **`koyo mcp` with no app** lists every app tool and offers to launch a macOS app
  (`koyo-term-mcp/src/tools.rs:17`, `koyo-term-mcp/src/launch.rs:129`). Needs: to list what
  the host serves.
- **Build scripts**: `script/cargo`, `script/bun`, `script/zig` pin macOS downloads;
  `script/check` and `script/lint` build the whole workspace, which can't build on Linux;
  `script/daemon-version` uses BSD `sed` and fingerprints the build machine's dependency
  tree, which differs on Linux.
- **CI**: Linux builders, and a Linux artifact, built before the app is bundled: the app
  carries its hash (7.6). `script/bundle`, `script/release` and
  `script/publish` are macOS tools throughout.

### 7.4 Keeping it running

- **On a Mac with the app**: the gateway, the terminal daemon, the agent host and the
  workspace service are launchd jobs the app registers, so they start at login and outlive
  a quit. Remote access on means they run: there is no separate switch for login.
- **On Linux**: a systemd user unit each, separate, so stopping one never kills another's
  processes. A daemon started from an SSH session or by the gateway would die with it.
  Running without a login needs lingering (8.4).
- **On a Mac with no screen**: launchd jobs in the user's own domain, loaded over SSH
  (8.5). A Mac has one set of jobs:
  when the app is first opened at the screen of such a Mac (D10), it replaces the jobs
  loaded over SSH with its own, waiting or asking first if terminals run. Jobs of a login
  at the screen can read the Keychain, which those loaded over SSH can't (7.7). How the
  two launchd domains are told apart and swapped is `[unverified]`.
- A remote client can't start a daemon, and nothing starts one on demand: while remote
  access is on, the service manager keeps all of them running. The agent host's idle exit
  (1.1) doesn't apply when it runs as a service. With remote access off, the app starts
  what it needs as today, the workspace service included.
- Switching remote access on or off moves the daemons between the app's own start and the
  service manager's, so the terminal daemon restarts and its terminals end. Koyo asks
  first when terminals run, as it does on quit. While it is on, "Stop everything" restarts
  the daemons empty: only switching it off stops them for good.
- **Tailscale.** A host is reachable only while its own Tailscale is up, which is the
  person's to keep (D2). The gateway waits for it and never starts it (5.2).
- **Sleep.** A sleeping Mac is off the tailnet and can't be woken through it. While remote
  access is on, the Mac is plugged in and the person has switched it on (10.1), the gateway
  holds off idle sleep. A closed lid still sleeps. Other sleep settings need root.
- **Hosts without systemd** (containers, Alpine, WSL without it) can't be always-on. Koyo
  says so and offers nothing in its place.

### 7.5 Where it lives

- **Mac**: Koyo.app, in `/Applications` or `~/Applications`. Data in the app's own folder,
  as today. One data folder, one key.
- **Linux**: versions under `~/.local/share/koyo/versions/<v>`, each holding `koyo` and
  `koyo-agent-host` and nothing else. The link `~/.local/share/koyo/current` names the one
  that runs, so `current/koyo` and `current/koyo-agent-host` are the paths that don't
  change and the only ones a job names; an update flips that one link and restarts. State
  beside it, never inside a version. The install needs no root; running with nobody logged
  in may (8.4). It needs glibc 2.34 or later.
- Everything the headless parts need is in the binary: the terminal engine is static, and
  its terminfo and shell scripts are written out at run time.

### 7.6 Updates

- A Mac host updates as the app does. The update must also run with no window: today it
  ends by opening the app (`app/updates/hand_over.rs:217`).
- A Linux host has no updater of its own and no signing key. A client that is ahead updates
  it: the client sends the version and the artifact's hash, and the host fetches, checks
  and switches. Every release of the app carries the hashes of its Linux artifacts, the
  same ones enrolment checks against (8.3). So what vouches for a Linux artifact is the
  client's own verified release.
- The request goes to the gateway, in a form that doesn't change (5.5). A Mac host asked to
  update runs the app's updater.
- An update restarts the services whose program it replaced.
- **An update that changes the terminal daemon ends every terminal on the host.** Nothing
  hands them over. So: it waits while terminals run, unless the
  person says to go ahead. A Mac app update today never touches a running daemon.
- A client connected while its host updates sees the host go and come back, and reattaches.

### 7.7 Agents on a host

- **The harnesses.** A host is an extension of its main machine, the Mac it was added from
  (`docs/hosts.md` H14, 5.2), and keeps the harnesses that Mac has at its versions, in copies of
  Koyo's own under `<data>/harnesses/`, apart from anything the person has on the host. A host
  follows the device whose code it joined with from its command line (`koyo remote join`, which
  Add Host's script runs): it records so as it joins, a record of kind `follows` named after the
  host whose value is that device's id. Joining so again with the same device's code, as Add
  Host run again does, admits it as the member it is, spends the code (4) and leaves the record
  as it is; with another device's code it rewrites it. A join in the window follows no one. Its gateway writes what the device is as a
  host in `<data>/gateway/as-host.json`: the main machine it follows, and what a process is
  given of Koyo's copies (below). It writes it as the device joins from its command line or
  follows another, and removes it only as the device stops following or leaves the pool; the
  gateway's stops, starts and updates leave it as it is, and a gateway started again writes it
  only where it says otherwise. No file on a device that follows none. A device records the version of each harness it has, a record of kind
  `harness` named `<device>/<harness>`, again whenever it changes, while a host of the pool
  follows it, and only then; a host records its copies'. A device no host follows that follows
  none records nothing and installs nothing, so a host switched on and joined from its command
  line (`koyo remote on`, then `join`) never records a harness or a file of the person's there.
  A host's record goes with it as it leaves the pool, so the device it followed stops recording
  once the last host following it leaves or follows another; what it recorded stays, read by no
  one. A host whose copy is missing or at another version than its main machine's runs that
  harness's own installer at that version, unattended, with `HOME` the copies' folder so all it
  writes lands there, and removes the programs of a copy whose harness the main machine no
  longer has, keeping its configuration folder: one install at a time, at the gateway's start
  and as whom it follows or its main machine's versions change, and a failed one again after a
  wait that doubles from 5 seconds to an hour. A copy already at its version is left as it is,
  whatever its installer would need. Claude Code's `install.sh` takes the version, as
  `bash -s <version>`; OpenCode's (`opencode.ai/v2/install`) takes `--version <version>`.
  Antigravity's `install.sh` installs only its latest, and nothing keeps Gemini CLI from
  updating itself, so neither is put on a host, and a host records nothing of either: the window
  says why from the harness itself, in a chat on the host (`docs/hosts.md` 5.2). Where an
  install stops, the host's record says why, which a chat on the host says, and it goes on with
  the other harnesses. A main machine installs nothing.
- **The harnesses' files.** A device a host follows records the listed files of its harnesses.
  A host takes its main machine's records of them alone, into its copies' folders, never the
  person's own; Claude Code's `mcpServers` into the copy's `.claude/.claude.json`. It records no
  files of its own, and a change made there stays until the main machine's next change of that
  file. A file the main machine removes is removed on its hosts. A device that is neither reads
  and records none.
- **Finding a harness.** One rule, `koyo-rs/koyo-daemon/src/harnesses.rs`, which the gateway
  calls and the agent host runs as `koyo harnesses <harness> --data <folder>`: on a host, the
  device whose `as-host.json` says it follows a main machine, Koyo's own copy alone
  (`<data>/harnesses/.local/bin/claude`, `<data>/harnesses/.opencode/bin/opencode`), asked its
  version in the environment that file gives Koyo's copies, so finding and what a process is
  given agree, the gateway down too; on any other device, Koyo's
  path setting in the agent host's `machine.json`, else the first program of its name on the
  login `PATH`, else where its own installer puts it under the home (`~/.local/bin/claude`,
  `~/.opencode/bin/opencode`, `~/.local/bin/agy`; Gemini's npm folder is on the `PATH`). Its
  version is what `--version` prints, read again whenever the file it leads to changes; the
  agent host keeps an answer until then, or until `machine.json` or `as-host.json` changes,
  and one for a harness it didn't find until a place it was looked for changes.
- **Plugins in a chat.** A chat's Claude Code session starts with
  `CLAUDE_CODE_SYNC_PLUGIN_INSTALL=1`, so it installs the plugins the person's `settings.json`
  enables before its first turn: started headless, it otherwise skips one not installed yet.
  A chat's start waits for that only while an enabled plugin isn't installed on that device,
  for as long as adding its marketplace and installing it take, with no limit of Koyo's.
- **What a harness is given.** Two parts, which the gateway decides and keeps in two files, of
  two lifetimes; the terminal daemon and the agent host give both to every process they start,
  at each start, over the login environment, Koyo's copies' first. Of Koyo's copies, on a host
  alone, in `as-host.json`, which follows from whom the device follows and stays while it
  follows: the copies' program folders, put first on the `PATH` of the login environment the
  terminal daemon or the agent host has; each copy's own folders by its own variables,
  `CLAUDE_CONFIG_DIR` for Claude Code, `OPENCODE_CONFIG_DIR` and `OPENCODE_DB` for OpenCode;
  and its auto-update off, `DISABLE_AUTOUPDATER=1` and `OPENCODE_DISABLE_AUTOUPDATE=1`. A
  process started while the gateway doesn't run still runs Koyo's copy in its own folders. Of
  the account in use, in `start-environment.json`, which goes as the gateway stops: its token
  (Signing in). The agent host's lookup of a harness gives both over the login environment,
  the account's file read again only once it changed. The agent host runs in the Claude folder
  of `as-host.json` as it starts: it sets its own `CLAUDE_CONFIG_DIR` to that one, where there
  is one, before anything reads Claude's files, and keeps and reads Claude's transcripts and
  settings there, else in `~/.claude`. Once `as-host.json` changes, at a join and never at a
  gateway's stop or start, it exits, and its service manager starts it again (launchd's
  `KeepAlive`, systemd's `Restart=always`), or its client as the app next asks, in the folder
  then given; a chat turn in flight there runs on across the gateway's updates.
- **Signing in.** Claude Code runs as the pool's account in use (`docs/hosts.md` 5.2): on a host
  always by that account's token for hosts, as Koyo's copy has no login of its own; on any other
  device by the token too, unless its own login is that account.
  On a host, no agent's status offers a command to run there, as Koyo puts each harness there
  itself (`docs/hosts.md` H14): Claude Code where the account in use has no token reports
  signed out and says to give the account one in Settings → Accounts on a computer with Koyo's
  window, and Claude Code not there yet reports missing and says Koyo puts it there at the
  version on the Mac the host was added from (`docs/hosts.md` 5.2) `[proposed]`.
  On any other device, every other agent, and Claude Code where the account in use has no
  token, is signed in on the machine it runs on: that machine reports missing and signed out
  (`host/providers/claude/catalog.ts:109`); the client shows the command to run in a terminal
  there, where today it shows a command to copy (`app/chat/composer/notes.rs:29`).
- **Linux**: Claude Code keeps its sign-in in a file, so a daemon can use it. Signing in
  over a terminal works with a link and a code.
- **Mac over SSH**: the Keychain is locked. A sign-in made over SSH lands in a file; one
  made at the screen is in the Keychain, where the daemons can't read it, and using `claude`
  at the screen moves it there. For Claude Code the token for hosts answers it, as it needs
  no Keychain; another agent's sign-in stays `[open]`.
- **Koyo's tools for an agent.** On a headless host only the terminal tools can work. On a
  Mac host with the app, the app's tools act in that Mac's window even when the person
  watches from another machine (`app/control/exec/beside.rs:15`). First scope: an agent on a
  remote host has the terminal tools.

---

## 8. Enrolling a host over SSH [proposed]

### 8.1 What SSH is for

Running one script on the host: it installs Koyo, sets it to keep running and joins this
Mac's pool. Tailscale must already be up on the host: the script checks, and doesn't
install it (D2). After that everything goes over the tailnet, and Koyo holds no SSH
connection. Koyo keeps the destination as typed, to offer the same command again.

### 8.2 The command

- `ssh -t <destination> <script>`, started in a Koyo terminal (D14): the system's `ssh`,
  with the person's config, agents, jump hosts and hardware keys.
- The script is the command's argument, so standard input stays the terminal and the
  script can ask for `sudo`'s password.
- It carries three things: the name the person gave the host, the host of the destination,
  which it calls the host by in all it says; the hashes of the release's Linux artifacts; and a
  code of this Mac's (4), made for this enrolment and good until it ends. The code shows in the
  host's process list for a moment; it is spent as soon as the host joins.
- Every step is safe to repeat. Running the command again, with a new code, is the repair.
- Koyo doesn't answer the host-key question, and doesn't switch checking off.
- **Copy Command** gives the script alone, for a shell the person already has on the host.

### 8.3 The sequence

| # | Step | Can fail on |
|---|---|---|
| 1 | Connect, in a Koyo terminal | Host key, password, one-time code, jump host |
| 2 | Probe: system, processor, libc, service manager, free space, Tailscale | Unsupported system; no systemd; Tailscale isn't up |
| 3 | git, when the host has none (`docs/hosts.md` H13): on Linux the system's package manager (apt-get, dnf, zypper or pacman) through `sudo`, which the script answers yes to itself, what `sudo` asks answered by the person in this terminal; on a Mac the script says to run `xcode-select --install` at the Mac's screen and stops, as macOS installs git no other documented way | No package manager it knows; `sudo` refused; a Mac without git |
| 4 | Fetch Koyo on the host and check it: a Linux artifact by the hash the command carries, the Mac app by Apple's signature | No route to the release; the check fails |
| 5 | Install, run it once, mark it complete | It won't run |
| 6 | Set it to keep running (8.4, 8.5), asking for `sudo` where it must | No rights to |
| 7 | Join: the host's gateway calls this Mac with the code, and the two pools merge | The host can't reach this Mac on the tailnet |
| 8 | Agents: the host's gateway installs Koyo's own copy of each harness its main machine has, at that machine's version (7.7), and its chats and terminals run as the account in use with that account's token (`docs/hosts.md` 5.2) | A harness Koyo doesn't put on a host, as its installer can't take the version or nothing keeps it from updating itself; one whose installer needs what the host lacks, or fails |

- Steps 2 to 7 are the script, and what goes wrong it says in the terminal.
- The hash travels on the authenticated connection, so fetching on the host is as good as
  sending the file. The Mac app can't carry its own hash: it is checked as an update is
  (`app/updates/signature.rs:1`).
- The mark of a complete install comes after the check, not after the files are there
  (Orca #48459).
- Step 7 runs from the host to this Mac. Where a tailnet's policy allows only the other
  direction, the person joins that way: a code shown on the host, typed on this Mac (10.4,
  10.1). It is the same act (4).

### 8.4 Linux

- A user unit per daemon, and `loginctl enable-linger` so they run with nobody logged in.
- A user may enable lingering for themself where the system's policy service runs
  (systemd's default since 2016); elsewhere it is one `sudo` command, which the script runs.
  Whether distributions keep that default is `[unverified]`.

### 8.5 A Mac with no screen

- The daemons are launchd jobs, never children of the SSH shell, which die with it.
- With someone logged in at the screen, the script loads the jobs into that login's
  domain, as the app does: an SSH session can (tested on macOS 27), and they read the
  Keychain.
- With nobody logged in at the screen there is no GUI domain; the jobs load into the
  user's own domain as background jobs, which takes `LimitLoadToSessionType` set to
  `Background`. The Keychain is closed to them (tested: "User interaction is not
  allowed").
- **After every reboot the host is offline until someone logs in over SSH.** Nothing
  documented starts a user's daemons at boot without root. The script offers the
  root-installed alternative as one `sudo` step.
- Its Tailscale must run with nobody logged in too, which is the person's to set up (1.3).
- **FileVault** (Apple silicon, macOS 26 or later): an SSH login with the password unlocks
  the disk; SSH drops while it mounts; the next login works.
- The Keychain is locked (7.7).
- A job loaded over SSH outlives the session, in either domain (tested on macOS 27, with
  a login at the screen).
- `[unverified]`, needing a Mac with no login session at all: that the user's own domain
  is there to load into. And for Koyo's own executable: that it reads `~/Documents`,
  `~/Desktop` and `~/Downloads`; a bare shell job is refused them.

### 8.6 Later

- **Repair**: the same command again (8.2).
- **Remove**: 4.
- **Update**: 7.6.

---

## 9. Tailscale: what the person needs

### 9.1 On every device

Tailscale installed, signed in to the same tailnet, and connected: on each computer, each
host and the phone. Koyo doesn't install it, sign in to it or keep it signed in (D2). A
host whose Tailscale signs out, as it does after 180 days unless expiry is turned off, is
offline to Koyo until the person signs it in again.

Not needed: MagicDNS (the pool and the code carry addresses), HTTPS certificates, Serve,
Funnel, subnet routers, exit nodes, port forwarding.

### 9.2 The tailnet's policy

A new tailnet's policy needs nothing. One made stricter must let the person's devices reach
each other on Koyo's port. `PORT` is Koyo's port:

```json
{ "src": ["autogroup:member"], "dst": ["autogroup:self"], "ip": ["tcp:PORT"] }
```

A host that is tagged in Tailscale is no longer the person's device to that rule, and needs
its own, with the person as the source:

```json
{ "src": ["alice@example.com"], "dst": ["tag:server"], "ip": ["tcp:PORT"] }
```

One direction between two devices is enough once both are in the pool (5.3). Koyo shows
these rules and can't apply them: that takes an admin of the tailnet.

### 9.3 What Koyo can tell, and can't

| What's wrong | What Koyo says |
|---|---|
| Tailscale's interface isn't there on this computer | "Tailscale isn't running on this Mac." |
| A host doesn't answer | "Can't reach koyo-studio." **Why?** lists what it may be: the host is off or asleep; Tailscale is off or signed out on it; the tailnet's policy blocks Koyo's port |
| A host doesn't answer the phone | The same list, and: Tailscale is off on the phone, or another VPN is on. The phone can't tell which |

A blocked connection is always a timeout, so a device that can't reach a host can only list
what it might be.

---

## 10. Screens and wording [proposed]

Minimal, to the point, in the voice of the existing Settings pages. Draft wording. Whether
and how the UI may name Tailscale is `[open]`.

### 10.1 A Mac someone sits at: Settings → Remote access

| State | Text |
|---|---|
| Reading | "Checking whether it's on", a spinner turning beside it, the switch dimmed until it's read |
| Off | Switch **Remote access**. "Reach your other computers' chats and terminals, and this one's from them, over Tailscale." |
| No Tailscale | "Tailscale isn't running on this Mac." |
| On | "On at 100.101.102.103." |
| Option | **Stay awake while plugged in**. |
| Your devices | The pool, the same list on every device: name and a state, "This Mac", "Connected", "Offline", "Needs Koyo 1.9 or later" with **Update**. **Remove**. Alone: "Only this Mac so far." Until the gateway lists them: "Looking for them", a spinner turning beside it. |
| **Add Device…** | A code, drawn for a phone to scan and written for a computer: "100.101.102.103 · 4821 9937". "Good for 5 minutes. The device that uses it can control Koyo on all your devices. So can everything running as you on it, agents included." |
| **Join…** | Two fields, **Address** and **Code**. **Join**. "That code didn't work." |
| **Add Host over SSH…** | 10.2. Beside it, what this build adds: a Mac or a Linux computer; a Mac alone, when it carries no Koyo for Linux; a Linux computer alone, when it wasn't released ("This build can't add a Mac: it was built here, not released."); or none, with no button. |
| Can't reach | "Can't reach koyo-studio." **Why?** lists 9.3, with **Show Rule** and **Copy**. |

When a device joins, every device says so once: "Felipe's iPhone joined your devices."

### 10.2 Add Host over SSH

| Step | Text |
|---|---|
| Ask | A field: `user@host`. **Add**. Beside it: **Copy Command** |
| Running | A terminal, where SSH and the script ask what they ask and say what they do. |
| No git, on Linux | In the terminal, before Koyo is fetched: "Installing git with apt-get…", then what the package manager says as it installs (`docs/hosts.md` H13). The script knows `apt-get`, `dnf`, `zypper` and `pacman`, runs it as root, else through `sudo`, and answers yes to it itself, as Add Server does for Incus (`docs/cloud.md` 6.6); only what `sudo` asks is the person's |
| No git, where it can't be installed | "Koyo needs git on buildbox, and there's no package manager here it knows. Install git, then run this again." / "Koyo needs git on buildbox, and apt-get didn't install it." The script stops |
| No git, on a Mac | "Koyo needs git on mini, and macOS installs it only at the Mac's screen: run xcode-select --install there, then run this again." The script stops: Apple's developer tools, which have git, install only through a window there |
| Waiting | "Waiting for buildbox to join", a spinner turning beside it (`docs/cloud.md` 6.6) |
| Done | "buildbox is ready for Cloud." (`docs/cloud.md` 6.6). Nothing of the harnesses: how Koyo's copy of each stands on buildbox is a chat's there to say (`docs/hosts.md` 5.2), and the sheet waits for none |
| A Mac with no screen | "After a restart, buildbox stays offline until you log in to it over SSH." |

### 10.3 The phone

| Screen | Text |
|---|---|
| First launch | "Koyo reaches your computers through Tailscale. Install it and sign in with the same account." **Get Tailscale** / **I have it** |
| Join | "Scan the code in Koyo → Settings → Remote access → Add Device." |
| Can't reach | "Can't reach koyo-macbook. Check that Tailscale is connected." |

- Scanning is the phone's only way in, and one scan is enough: the phone is then admitted
  on every host in the pool and shows them all, those added later too.
- Any host shows the code: a Mac in its window, a host with no screen in a terminal, by
  `koyo remote code` (10.4).
- Once in, the phone shows the same "Your devices" list as 10.1, and can remove a device.
- Its first screen is the pool's projects, one list whatever hosts hold them, as the window's
  sidebar has them (`docs/hosts.md` 6.1, 6.6): no section for a host. A project's screen has a
  section for each of its worktrees, wherever it is, its row naming the host after the branch,
  quieter, and how the host stands while it isn't connected, in Your devices' words:
  "fix-login  koyo-macbook · Offline", "· Reconnecting…", "· Set up again", "· Needs Koyo 1.9
  or later". A host that can't be reached keeps its projects, its worktrees and what's open in
  them listed as the phone last heard them since it opened. A host set up again is joined from
  Your devices' **Join…**. The phone doesn't move a worktree.

### 10.4 A host's own commands

| Command | Prints |
|---|---|
| `koyo remote on` | "On at 100.101.102.103." Or: "Tailscale isn't running here." |
| `koyo remote off` | "Remote access is off." |
| `koyo remote code` | A code, drawn for a phone and written for a computer |
| `koyo remote join <address> <code>` | "Joined. 4 devices." Or, for a device in the pool already: "Already one of your 4 devices." |
| `koyo remote devices` | The pool's devices and their states |
| `koyo remote remove <device>` | "Removed Felipe's iPhone from your devices." |

### 10.5 The sidebar

One list of projects, whatever hosts hold them, with no section for a host: a worktree on
another host has the host's name on its row, and "Offline" or "Reconnecting…" while it can't
be reached (`docs/hosts.md` 6.1).

While a host can't be reached, its terminals, chats and projects are each tried again after a
wait that grows from a second to half a minute. Once the gateway says the host connected
again, all three are tried at once and the waits start over (`koyo/src/hosts/retry.rs`), so a
host's worktrees, with their terminals and chats, are back in the window as the gateway reaches
it.

---

## 11. The phone [proposed]

- It uses the Tailscale app on the phone, as every device uses its own Tailscale (D2).
- Native, speaking the same protocols through the same gateway. Terminals with
  the same engine. Its numbers must match the host's, as
  any client's (5.5).
- Its core, `koyo-phone`, follows each connected host's projects and the worktrees of every
  one, and hands the app the pool's projects as one list (`koyo-phone/src/projects.rs`): each
  project once, by its key, and each worktree once, by its id, on the host it's current on,
  the copy that moved most while a move settles, else the one listed last (`docs/hosts.md`
  3.1, 3.2). The window groups by key and id in its own model (`Workspace::set_worktrees`),
  which holds its tabs too, so the two don't share code. A host's lists stay as it last listed
  them while it can't be reached, and go when it's removed.
- Its key is in the system's key store (4).
- Raw sockets to a host's tailnet address need no local-network permission and no
  transport-security exception on iOS.
- iOS ends an app's connections when it's suspended. Opening it reconnects and resyncs,
  which the protocols do.
- No notifications while closed (D12).

---

## 12. Limits

- Every device needs Tailscale installed and connected. Koyo can't see its state beyond
  whether its interface is there, and can't fix it.
- A code is the only gate into the pool: Koyo doesn't know whose device presents it.
- A code names an address and not a key: the joining device trusts the Koyo that answers
  at that address, which is the tailnet's word for whose machine it is.
- A pool is meant for one person. A team can't share a host.
- Every member is trusted alike. A device in the pool controls every host's terminals, so
  it can add a device of its own, and removing it later doesn't remove what it added:
  each device added shows in every device's list, and is removed there.
- A pool holds 1024 devices over its whole life, removed ones included.
- The pool's copies agree only after contact: a host that was off learns of a device added
  or removed when it next talks to another.
- Nothing says which of the person's devices typed or closed something.
- Removing a host turns its remote access off; Koyo stays installed on it.
- A Linux host updates only when a client that is ahead asks it to.
- Koyo can't repair a host by itself: the person runs the enrolment command again.
- A client and a host whose protocol numbers differ don't work together until the one
  behind is updated.
- A sleeping or switched-off machine can't be reached or woken.
- A Mac with no screen is offline after a restart until someone logs in over SSH, unless a
  root-installed service is set up.
- Hosts without systemd can't be always-on.
- An update of the terminal daemon ends the host's terminals.
- A device that can't reach a host can't tell why (9.3).
- An agent in a chat on a remote host has the terminal tools only (7.7).
- A remote chat or terminal lacks what needs files and git on the host (6.9).
- Where work runs and what moves with it have limits of their own (`docs/hosts.md` 8).

---

## 13. Testing [proposed]

- **Two hosts on one Mac.** Two data folders, each with its daemons; the client holds the
  second as another host and connects straight to its sockets. Everything in 6 but the
  route through the gateway's socket (6.8) is testable this way, with no gateway and no
  Tailscale.
- **The gateway, in Rust tests.** Three gateways on loopback addresses standing in for
  Tailscale's interface: keys proven both ways, a code used once, a wrong code, joining and
  removing, the pool merging, a member's address changing, forwarding, the heartbeat. No
  Tailscale in CI.
- **Each daemon**: several clients at once (closing everywhere, size), attachments in
  pieces, a client whose number differs.
- **SSH enrolment** against real machines: a Linux box per supported system, and a Mac
  with no login session.
- **Real-surface QA**: two Macs and a Linux host on a real tailnet, driven as a person,
  with Tailscale switched off and on under them.

---

## 14. Order of work [proposed]

| # | What | Done when |
|---|---|---|
| M0 | The `[unverified]` facts, on real machines (15) | Each is answered |
| M1 | A host in every identity; clients that only connect; an offline state | One Mac shows a second data folder's chats and terminals as another host, over a Unix socket |
| M2 | The daemons for several devices: shared lists, size, attachments, the host's own settings, reads through the connection, protocol numbers | Two clients on one host don't step on each other; a client whose number differs is told which side is behind |
| M3 | The headless binary, the workspace service, the Linux builds and their services | A Linux machine runs a chat and a terminal with no app, under its services, driven by M1's test run on that machine |
| M4 | The gateway: Tailscale's interface, keys, the pool, codes, forwarding | Two Macs: one shows the other's chats and terminals, and a device added on one is admitted on the other |
| M5 | Settings → Remote access; the Mac's launchd jobs; awake while plugged in | A person sets it up with no terminal |
| M6 | Enrolment over SSH: Linux, then a Mac with no screen; host updates and repair | Add Host works from a field to a running chat |
| M7 | The phone, and the code it scans | — |

M1 to M3 need no Tailscale and are most of the work.

---

## 15. Open and unverified

**Tested on 2026-12-06**, on two Macs with macOS 27, one with Tailscale's standalone app
and one with `tailscaled`:

- Tailscale's own IPv6 range finds its interface under both (5.2).
- A listener tied to that interface can't be reached by a neighbour on the LAN (5.2).
- A launchd job loaded over SSH outlives the session, in the screen login's domain and in
  the user's own; the second needs the `Background` session type and can't read the
  Keychain (8.5).

**Tested on 2026-12-07**, with the app, the headless host and the phone app built from this
work:

- Two Macs on one tailnet, a MacBook and a Mac mini reached over SSH: Settings → Remote
  access, the `koyo remote` commands, the pool and its codes, the listener, hosts in the
  window, terminals and chats on the other Mac, and the jobs kept running: every row of the
  QA matrix passes.
- A Mac whose jobs were loaded from a shell, with someone logged in at its screen, then the
  app opened on it: no question, and the app uses those jobs (7.4).
- The phone, in the Simulator, joining by a code handed to its scanner: every screen of
  section 11, against the two Macs.
- Linux: both artifacts run on Debian 12, Ubuntu 22.04, AlmaLinux 9, Ubuntu 26.04 and Fedora
  45. Enrolment, repair, lingering with polkit, with one `sudo` rule and with neither,
  removal, and updates by hand and by request, on Debian 12 hosts running systemd in
  containers, on a network with Tailscale's address ranges. Nothing of Tailscale's ran there.

**Unverified, and the design leans on them:**

- Tailscale's interface under the Mac App Store app, and under Tailscale itself on Linux
  (5.2).
- The listener against a LAN neighbour on Linux (5.2).
- A Mac with no login session at all: the user's own launchd domain, Koyo's own executable
  reading the person's folders, and the app taking those jobs over once someone logs in
  (8.5, 7.4).
- Whether Tailscale's Mac app stays connected with nobody logged in (1.3).
- Linux distributions other than Debian 12 keep systemd's default for lingering (8.4).
- The phone on an iPhone: its camera reading the code, and the name it gives itself (11).

**Not run, for want of a published release:**

- Add Host over SSH enrolling a Mac from nothing, and a Mac host updating when asked (8.3,
  7.6): both fetch a signed release.
- "Needs Koyo 1.9 or later" with **Update** between two releases (5.5).

**Open:**

- A Mac with no screen starting at boot before anyone logs in (8.5): not built.
- A Claude sign-in on a Mac host reached over SSH (7.7).
- A pasted image in a remote terminal (6.4).
- Duplicate notifications across devices (6.3).
- Naming Tailscale in the UI (10): Tailscale publishes no rules for third parties. Its
  press kit covers the logo only.

---

## 16. Prior art read

| What | Where | Commit or version |
|---|---|---|
| T3 Code | `pingdotgg/t3code` | `d7cdf038`, `8ec98d15` |
| Orca | `stablyai/orca` | `54860279`, `33c7d1f9` |
| Zed's SSH transport | `zed-industries/zed`, `crates/remote/src/transport/ssh.rs` | `344bcda0` |
| Tailscale | `tailscale/tailscale` | v1.106.3, `07fad020` |
| libtailscale and TailscaleKit | `tailscale/libtailscale` | `da5e1020` |
| OpenSSH | `openssh-portable` | `0b7ebf77` |
| systemd | `systemd/systemd` | `b1bc1f30` |
| Local network privacy on macOS | Apple TN3179 | revised 2026-10-06 |
| FileVault over SSH | `man 7 apple_ssh_and_filevault` | macOS 26 |
