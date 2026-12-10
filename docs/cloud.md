# Koyo Cloud: Linux servers where every worktree is its own container

Specification, written 2026-12-08 on `schulzfel/remote-access`. Author of the vision: Felipe
Schulz. Drafted with Claude. Source of truth for where work runs on a server; update it when a
decision changes.

It builds on `docs/hosts.md` and `docs/remote.md`, and replaces these parts of them for a Linux
server: where a worktree lives on a host (`docs/hosts.md` 3.2's folder in the worktrees folder,
3.3's worktrees beside Koyo's repository), the arrival and the parked copy of a move there (4.3
steps 6 to 9, 4.5), what a harness started there is given (5.2, for the processes of a
worktree), New Worktree's **On** (6.4), the list of **Move to** (6.2), the user Koyo runs as on
a Linux host (`docs/remote.md` 7.5, 8.4), and the Mac half of Add Host (`docs/remote.md` 8.5,
10.2's "No git, on a Mac"). Everything else of `docs/hosts.md` stands: projects, identities, the
move's sequence, chats on the move, harnesses on every host, one account for every device.

Status marks: `[decided]` (the owner's call), `[proposed]` (designed here, confirmed by
implementation), `[unverified]` (a fact the design leans on that nobody has tested yet).

---

## 0. Vision in one paragraph

A person who has a server runs work in Koyo's cloud: New Worktree offers this Mac or Cloud, and
Cloud is one of their Linux servers, picked by name. Each worktree there lives in a container of
its own, made in seconds from its project's snapshot, with everything it needs inside: the
checkout, the tools the project's `.koyo/` names, its dependencies, its terminals, its agents and
what they leave behind. Removing the worktree deletes the container, and nothing of it is left on
the server. A project that has no `.koyo/` yet is set up once by an agent, in a container of its
own: it writes `.koyo/`, proves the project runs, and the person saves it.

---

## 1. Context

### 1.1 Koyo hosts today (facts, 2026-12-08, at `9d6209966`)

Paths are under `koyo-rs/` unless they start with `koyo-js/`. The full map is
`.artifacts/cloud/code-map.md`.

- **A Linux host is a folder per worktree.** Add Host over SSH runs one script
  (`koyo-host/src/enrol/enrol.sh`) that installs git (H13) and Koyo as the user SSH signs in as,
  starts four systemd user units (terminal daemon, agent host, workspace service, gateway) and
  joins the pool. A worktree made there is `git worktree add` in
  `~/koyo/workspaces/<project>/<name>`, of a bare repository Koyo keeps in its data folder
  (`docs/hosts.md` 3.3), its base fetched over Koyo's own wire (H8).
- **Every git command goes through one wrapper** (`koyo-git/src/command.rs`, `git -C <dir>`),
  and the workspace service reads and writes a few files of a checkout itself: its record in the
  checkout's git folder (`koyo-workspaced/src/record.rs`), the ignored files a move offers and
  carries, a snapshot's private index, and a watcher on git's metadata that follows a checkout's
  changes.
- **A terminal starts in one place** (`koyo-termd/src/session/pty.rs` `spawn`), which checks
  that its folder exists, gives it the account's token (`CLAUDE_CODE_OAUTH_TOKEN`, from the
  gateway) and Koyo's terminal resources (`TERMINFO`, shell integration) from the user's cache
  folder; a signal to a terminal goes to its process group (`signal_group`).
- **The agent host starts a harness through one wrapper**
  (`koyo-js/koyo-agent-host/src/providers/shared/spawn.ts`), which Claude's SDK reaches as
  `spawnClaudeCodeProcess` through a `Place` (`claude/options.ts`). It gives every Claude chat
  Koyo's own tools (`koyo mcp`). A CLI chat runs `koyo cli-chat run` in a terminal, which asks the
  agent host for the CLI's launch and becomes it, and reports through `koyo cli-chat report`.
- **The agent host reads and writes Claude's folder and the worktree's files itself**: the
  transcripts, under one `CLAUDE_CONFIG_DIR` for the whole host (`claude/conversations.ts`, the
  SDK's `getSessionMessages`), to resume, rewind and move a chat; a worktree's files, to check
  before rewinding them (`threads/rewind.ts`).
- **Removing a worktree keeps its branch** in the repository unless the person asks
  (`koyo-git/src/remove.rs`).
- A host says its system only to a move's arrival (`koyo-workspace-wire/src/moves.rs`
  `Arrived { system }`); its facts and the pool don't.
- **The app reaches a host's worktree only through its terminals, chats and workspace service.**
  Files, the editor and the Changes panel are this Mac's alone (`docs/hosts.md` 8).
- Linux hosts were built on this branch and never released.
- Nothing in Koyo knows containers, Nix or a `.koyo` folder.

### 1.2 Cursor's environment setup (facts, observed 2026-12-08)

Observed in the owner's Cursor on `contabull/monorepo`; screenshots and the setup agent's own
answers are in `.artifacts/research/cursor-env-setup/`.

- **A setup agent writes the environment.** "Set up Environment" opens a dialog, then a chat
  with an agent in a VM of its own that discovers the project, installs what it needs, runs
  install twice, runs start through a login shell, runs lint, types, tests and a build, starts
  the product and looks at it, then proposes. Saving is the person's, in a panel beside the chat
  with the install and start scripts, secrets, network access and **Save**.
- **Scripts:** `install` (dependencies, built into the snapshot), `start` (every boot), a rare
  `baseInstall` (system packages).
- **One VM per agent**, made from the environment's snapshot, hibernated when idle and deleted
  later.
- **Secrets are asked for by name** when the product fails without them: "Agent is blocked · Add
  12 missing secrets", and nothing is proposed until each is added or skipped. The agent ran the
  project's migrations against production and development.

### 1.3 Incus on a server (facts, 2026-12-08)

Tried by hand on `vmi3823688` (Debian 13, kernel 6.12, 8 cores, 23 GiB, ext4, a KVM guest
without `/dev/kvm`), Incus 6.0.4 from Debian. Evidence: `.artifacts/cloud/m0/` (F01 to F17).

- **Install.** Debian's `incus` pulls the VM stack (qemu, ovmf, 593 MB); `incus-base` is
  containers alone. `btrfs-progs` isn't pulled, and `lxcfs`, which makes a container see its own
  limits, is enabled but not started. Making a btrfs pool on a file and a NAT bridge takes 9 s and
  leaves the host's network and SSH as they were (F01).
- **A host firewall can cut containers off.** `vmi3823688`'s own nftables input chain drops
  everything not listed, so its containers' DHCP and DNS requests to the bridge never reach
  Incus's server: no address, no names. An accept in another table can't undo a drop, so the
  accept has to be in the person's own chain that drops (F02), where Add Server puts it (3.1).
- **Containers are unprivileged** (root inside is uid 1000000 on the host), and a container from a
  cached image starts in 4 s (F02).
- **Limits are what a container sees.** With cores 1 to 7 and 20 GiB, `nproc` says 7 and `free`
  says 20. Past its memory limit the kernel kills inside the container alone, and the host is
  untouched (F03).
- **A copy of a snapshot is the fast way.** Copying a 1.4 GiB container's snapshot takes 0.6 s
  and the copy owns 7.5 MiB of its own; publishing it as an image takes 2 m 40 s and its first
  launch 55 s (F05). Deleting a container gives the pool its space back at once; the pool's file
  on the host shrinks at the next trim, weekly on Debian (F12). Stop takes 2.6 s, start 4 s (F11).
- **`incus exec`** passes the folder, the environment, input and output byte for byte, stdout and
  stderr apart, the exit status, and a terminal with its size. Killing the client ends the process
  inside, whatever the signal; a signal to the client reaches the process it started, not that
  process's own children. `--user` leaves `HOME`, `USER` and `LOGNAME` empty and drops the user's
  other groups (F06). The CLI takes the environment as arguments, which every user of the server
  can read.
- **A server's folder shared into a container read-only** (`shift`) works on ext4, and every
  write from inside is refused (F08). Folders both sides write need the server's user mapped to
  the container's; mapping the server's root breaks `lxcfs` and makes the container's user root
  on the server (F16). Symlinks across shares at the same absolute path resolve on both sides,
  and a share under `/root` can't be reached by a container's user.
- **The server's programs run inside** when every library they link is in the container (F14).
  A server's socket reaches into a container through a proxy device (F09), and so does a port
  (F10). Incus's API gives a file the owner and mode it is sent with when it makes the file;
  one written over keeps its own (`incus file push` sets them over one too, through SFTP, F15).
  Koyo needs no more: what it writes into a container is either new there (the `.env` files in
  a new container, a move's carried files, never over one that is there) or its own, rewritten
  (its terminal resources, its record).
- **Memory protection needs root.** A system unit can lower its kill order; a user unit of a user
  that isn't root is silently refused it (F13). A user in `incus-admin` drives Incus without
  `sudo`; Incus's per-user socket forbids snapshots and proxies (F17).
- `[unverified]`, waiting on the firewall: Nix in a container, git's negotiation between a host
  repository and a container's, and a real project's install in a snapshot.

---

## 2. Decisions

**C1 [decided] Cloud is the person's Linux servers.** New Worktree and **Move to** offer this
Mac or Cloud; Cloud then names a server, picked from those the person has. A person with no
server sees Cloud dimmed, with where to add one. The owner: "i like the idea of naming the thing
'cloud' and then select which instance (with the ones that are available), since our users will
have or not have servers, running in the `cloud` is selecting one remote host." The UI calls the
machine a server; "instance" stays out of it, as Incus calls each container an instance.

**C2 [decided] Only Linux servers are Cloud, and Mac hosts are frozen.** Add Host takes a Linux
computer, and stops on a Mac with its sentence (6.6). Nothing offers a Mac host as a place for
work: Cloud and **Move to** list Linux servers alone. The Mac host's code stays where it is,
unoffered; a Mac already in the pool keeps what it holds, and its worktrees can be moved to this
Mac or to Cloud. The owner: "for now, i think we should only keep the linux hosts for cloud, and
enforce this model, that is the cleanest starting point, we can [freeze] the macOS work without
removing it for now."

**C3 [decided] Every worktree on a server is a container of its own, with everything inside.**
The checkout, its repository, its dependencies and caches, its services, its terminals, its
agents' processes and their state (Claude's transcripts, checkpoints, caches) all live and run in
the worktree's Incus container. Removing the worktree deletes the container. The owner: "why
having the worktree outside of the container? that would quickly trash the machine since agents
are notably messy, they tend to accumulate stuff overtime saturating the hard drives. if we keep
everything inside the container then no need to clean up after." Rejected: a folder per worktree
on the server (today's model; what agents leave behind is Koyo's to clean); a VM per worktree (a
rented server often can't run VMs, as `vmi3823688` can't, and a VM holds its memory whole).

**C4 [decided] The server's containers share the whole machine, less a headroom for the host.**
One core, 3 GiB of memory and 20 GB of disk stay the host's; every container may use the rest
(3.4). The owner: "let's start with a simple model, make incus use the entire machine resources,
keep a headroom for the host." Rejected for now: splitting a server into fixed shares.

**C5 [decided] A project's environment is `.koyo/` in its repository.** `flake.nix` and
`flake.lock` name the tools through Nix, and `koyo.yml` says how to install and start the
project (3.5). It is committed and reviewed like code, and a worktree runs in the `.koyo/` of its
own commit. The owner: "we could actually have a .koyo folder and use it to add the .nix files
that it needs". Rejected: an environment kept by Koyo outside the repository, as Cursor does by
default (two sources of truth, and nothing to review).

**C6 [decided] A project with no environment is set up by an agent first.** Cloud for such a
project offers **Set Up Environment** in place of making the worktree, so no worktree starts in
the wrong shape. A setup agent, in a container of its own, writes `.koyo/` and proves the
project runs; a panel beside its chat shows what it wrote, and **Save** keeps it (4). The owner:
"regarding creating the .koyo folder with the config, that should be an agent. environment
setup (that's how claude does in the cloud, and it's also how cursor cloud does it). but you
can't actually do that if you go through the create worktree and select the host, if the host
has no config, it will start in a wrong host shape", and of Cursor's dialog: "i want a screen
like this".

**C7 [decided] Secrets are the project's own `.env` files, copied in.** No secrets screen. The
files `docs/hosts.md` 4.4 offers (`.env`, `.env.*`, `.envrc`, `.dev.vars`, ignored, at most
1 MB each and 200 in all) are copied from this Mac's checkout of the project into each container
New Worktree makes for it, the setup's included; a move carries the worktree's own (4.4). The
owner: "i don't want to copy the secrets stuff, it's easier to do what we wanted, to copy the
.env and then have it work that way." Rejected: Cursor's secrets asked for by name, which block
the setup until the person answers.

**C8 [proposed] Koyo's services stay on the server and reach a worktree only through Incus.**
The terminal daemon, the agent host, the workspace service and the gateway run on the server, as
its user `koyo` (C10). Everything they do in a worktree (start a shell, run git, start a harness,
read a transcript, write a file) goes through Incus's API, as the container's user, in the
project's environment. Nothing of a worktree is a folder of the server's, and nothing a container
can write is ever run, read as a program's configuration, or written through by the server.
Rejected: Koyo's services inside each container (a gateway, an agent host and the harnesses'
copies per worktree); the server's harness folder shared into every container to be written (a
container could change what the server runs, and what one project's agent writes there reaches
every other's).

**C9 [proposed] Koyo talks to Incus over its API, never through its command line.** One client of
Incus's REST API on its socket, in Rust, used by every service, and by `koyo container exec` for
the agent host. Why: the command line would put the environment a process is given (the
account's token among it) in arguments every user of the server can read (F06), and exec's
control channel carries a terminal's size and signals. The environment goes in no exec's
request either: Incus puts a request's environment on the command line of the process it runs
the command with, `incusd forkexec … -- env NAME=value … -- cmd …`, which `ps` shows every user
of the server (seen on `vmi3823688`, 2026-12-09). Koyo writes it to a file in the container
instead, which the process's first step reads and removes (3.3). Rejected: the `incus` command;
the environment in exec's request.

**C10 [proposed] Koyo runs on a server as a user of its own, `koyo`, never as root.** Add Server
makes it, in Incus's admin group, and installs and runs Koyo as it, whoever the person signs in
over SSH as. Why: many servers are reached as root, as `vmi3823688` is, and Koyo's services
should run with what they need and no more; its home, `/var/lib/koyo`, can be shared into a
container at the same path, which `/root` can't (F16). The person's own account on the server is
never Koyo's. Rejected: Koyo as the user SSH signs in as.

**C11 [proposed] A worktree on a server is known by its folder, in Koyo's own folder.** A
worktree's checkout is `/var/lib/koyo/work/<name>` in its container, the container is named
`<name>` in Incus's project `koyo`, and the name is unique on the server. On a server, a folder
under `/var/lib/koyo/work/<name>` is the container `<name>`'s, by definition: Koyo owns that
folder on the server and never makes it there, so nothing else can be at that path. Every part of
Koyo that knows a worktree by its folder (terminals, chats, transcripts, the workspace service's
records, moves) keeps doing so, and finds the container from the folder. Rejected: one folder
for every worktree (`/work`), which can't tell two worktrees' chats apart; carrying a container
beside every folder on three wires, which says what the folder already says.

---

## 3. The model [proposed]

### 3.1 A server ready for Cloud

- **The user `koyo`** (C10): a system user, home `/var/lib/koyo`, in `incus-admin`, its user
  manager kept running (`loginctl enable-linger`), and a drop-in of the system's that gives that
  manager and every unit under it a kill order of -900 (3.4). Koyo is installed in its home and
  its four services run as its user units, as `docs/remote.md` 8.4 says of any user.
- **Incus**, from the system's package manager (`incus-base` where there is one, else `incus`,
  with `btrfs-progs`), and `lxcfs` running. Incus answers the user `koyo` as the workspace
  service asks it: its REST API at `/var/lib/incus/unix.socket`, which Add Server asks as
  `koyo` with Incus's own client (`incus info local:`) once `koyo` is in `incus-admin`. Add
  Server enables and starts `incus.socket` where it isn't, and where nothing answers, restarts
  `incus.socket` and `incus.service` and asks again: a purge of Incus takes the socket file with
  `/var/lib/incus` and leaves the unit running, which installing Incus again doesn't restart.
- **The firewall lets the containers through.** Add Server lets Koyo's containers reach the
  server's DHCP and DNS on `koyobr0` (UDP 53, 67 and 547, TCP 53), and no other service of the
  server, as agents with every right run in them, through the firewall the server runs, where it's
  one Koyo knows. What they send on, out through Incus's NAT, stays open. The rules name the
  bridge, which the workspace service makes later, and last through the server's restart and the
  firewall's own.
  - **firewalld**, running (0.9 or later, which has policies; Debian 13 ships 2.3, Fedora 44
    2.4): a zone of Koyo's, `koyo` (`/etc/firewalld/zones/koyo.xml`), holding `koyobr0`, its
    services `dhcp`, `dhcpv6` and `dns`, IPv6's neighbour discovery let in (neighbour
    solicitation and advertisement, router solicitation, without which no IPv6 packet finds its
    way on the bridge, DHCPv6's included), its target `DROP` for everything else in; and a policy
    of Koyo's, `koyo-out` (`/etc/firewalld/policies/koyo-out.xml`), from `koyo` to `ANY`, target
    `ACCEPT`, which lets the containers' traffic on to every other zone. A zone's own `forward`
    is between its own interfaces, so it wouldn't. Both are written for good and loaded by
    `firewall-cmd --reload`.
  - **ufw**, active: `ufw allow in on koyobr0 to any port 53,67,547 proto udp` and `ufw allow in
    on koyobr0 to any port 53 proto tcp`, as Incus's documentation narrows them, and `ufw route
    allow in on koyobr0` and `ufw route allow out on koyobr0`; ufw keeps them, and its own rules
    let IPv6's neighbour discovery in.
  - **The ruleset `nftables.service` loads**, which Incus's documentation doesn't cover: the
    person's `/etc/nftables.conf` is left as it is, and a unit of Koyo's own,
    `koyo-nftables.service` (after and part of `nftables.service`, its reloads passed on), runs
    `/usr/local/lib/koyo/nftables` each time the ruleset is loaded: at boot, on a restart and on a
    reload. It puts the two rules of 6.6, marked `comment "koyo"`, first in each filter chain on
    the input hook of an `ip`, `ip6` or `inet` table whose policy is drop, where the chain hasn't
    them (1.3). A ruleset with no such chain gets the unit all the same, for the day it has one.

  A firewall Koyo doesn't know is left as it is; the network check below finds what it drops.
- **Koyo's Incus objects**, beside anything the person has made: the pool `koyo` (btrfs, on a
  file sized to the free disk less 20 GB when it is made) and the network `koyobr0` (a bridge
  with NAT, each container's port isolated from the others'), which Incus keeps outside its
  projects, as a bridge can't be in one; the projects `koyo` and `koyo-environments`, which use
  that network and keep profiles of their own; and in each, the profile `koyo` (3.4, and the
  shares of 3.3). The workspace service makes them as the user `koyo`, and never changes an
  Incus object but these.
- **Once Incus has started its containers.** The workspace service prepares the server each
  time it starts, the server's boot among them, and first waits for Incus to say it's ready
  (`/internal/ready`, which `incus admin waitready` asks), for at most the 10 minutes systemd
  gives Incus's own start. Incus answers its API as soon as it starts, then starts the containers
  it starts at boot one by one, and meanwhile refuses a change to a profile one of them uses
  ("Instance is busy running a "start" operation"). The profile `koyo` follows the kernel's
  memory (3.4), which a new kernel moves by a few hundred kilobytes, so the first preparation
  after a boot into one changes it. Incus still starting after 10 minutes leaves Cloud not ready
  there, saying so, and **Try Again** prepares it anew.
- **The base** `base-<recipe>`, a stopped container's snapshot in the project
  `koyo-environments` (copied from in a second, F05): Debian 13 with Nix (flakes on), git, `sudo`
  and a locale, and the user `koyo` (uid 1000, home `/home/koyo`, bash, `sudo` with no password by
  a rule for the user, as `incus exec --user` drops groups). The workspace service builds it from
  Incus's Debian 13 image when it is missing, and names it with its recipe's version.
- **The containers have a network.** Before it builds the base, which needs one, the service
  proves it with a container of Incus's Debian 13 image on `koyobr0`: an address, a name
  resolved, an HTTPS connection out. When it fails, as behind a firewall Koyo doesn't know, Cloud
  isn't ready on the server, with the reason (6.6).
- **The server's facts** (`host.facts`) say its system, and for Cloud: Incus's version, the
  pool's size and free space, and readiness: ready, being prepared (and what it is doing), or not
  ready (and why).
- **Each device of the pool says its system** when it joins, and the pool keeps it, so a Linux
  server offline when Koyo opens is still listed under Cloud ("Offline"), and a Mac never is.

### 3.2 A worktree on a server

- **Its container** is named as its folder (C11), from `<project>-<worktree>`: lower-case
  letters, digits and `-`, starting with a letter, at most 50 characters, made unique on the
  server with `-2`, `-3`. Its checkout is `/var/lib/koyo/work/<name>`, owned by `koyo`.
- **Its repository** is the container's own, `/var/lib/koyo/repository.git`, and the checkout is
  a worktree of it. Its remotes are the project's. New commits reach it from the server's
  repository of the project (`docs/hosts.md` 3.3), shared into every container of the project
  read-only, fetched from locally.
- **The server's repository keeps every branch of every container.** The worktree's own branch
  is kept as itself: a branch is the current one of one worktree on a server at a time, as git
  keeps a branch in one checkout, so New Worktree and an arrival refuse a branch another of the
  server's worktrees has ("vmi3823688 has fix-login in another worktree."). Every other branch
  the container has (one an agent made) is kept under `refs/koyo/worktrees/<id>/`, and so is the
  branch an agent switched the checkout to while another of the server's worktrees has it. The
  workspace service fetches them whenever they move and once more before the container is
  deleted, so another worktree can be based on the work and nothing is lost with the container.
- **Its record** is Koyo's record as today, in the checkout's git folder, read and written
  through Incus: the worktree's id, its moves, current or parked, the hosts holding parked copies.
  The workspace service lists a server's worktrees from the containers in Incus's project `koyo`,
  which holds worktrees alone; the base and the snapshots are in the project `koyo-environments`.
- **Current** worktrees' containers are kept running: Koyo starts one it finds stopped, and the
  server starts them when it boots. **Parked** ones are stopped and stay stopped.
- **Following its changes**: the workspace service watches each running container's git metadata
  through a watcher it runs in the container (Koyo's own `koyo`, shared read-only, 3.3).
- **Removing it** fetches its branches into the server's repository (the worktree's own branch
  isn't kept when the person chose to delete it, as today), then deletes the container, and
  forgets its chats. Its sheet counts what would be lost against the server's repository.

### 3.3 What runs in a container, and how

- **Nothing runs in a container before it's up.** Incus says a container runs once its init
  does, before its own systemd has set up `/run/systemd`, and long before its network or its
  resolver: a name looked up as its address comes can find nothing answering yet (seen on
  `vmi3823688`, 2026-12-09: the first network check on a clean server, its container just
  unpacked onto a new pool, failed its lookup; on a scratch bridge its DHCP address came 94 ms
  before `systemd-resolved` had started). systemd's tools can't wait for systemd itself before
  `/run/systemd` is there: `systemd-networkd-wait-online` and
  `systemctl is-system-running --wait` both fail at once (seen on `vmi3823688`, 2026-12-09, in
  a container 0.48 s into its boot; every network check of a clean server failed so, saying no
  address came). So the container's systemd says when it runs, through Incus's guest API: Koyo's
  unit `koyo-ready.service`, which a drop-in of `multi-user.target` wants (a file like the unit,
  where `systemctl enable` would make a link), sets the container's state to Ready
  (`PATCH /1.0` with `{"state":"Ready"}` on `/dev/incus/sock`). Koyo writes the unit and the drop-in into each container it makes from
  Incus's image, the network check's and the base's, before it starts it. Every other container
  is a copy of one that has them: an environment's container is copied from the base, and a
  worktree's from its environment's snapshot (3.5), so each has the unit the base had, whose
  recipe's version covers it (3.1). A container made before the unit existed has none, and
  nothing gives it one: only test servers of this unreleased branch made such containers. Koyo
  can't start, remove, park or move one: each waits for its system to say it runs, and fails
  after 2 minutes; `incus delete --force` removes it.
  Koyo runs nothing in a container before its systemd has said it runs, whoever started it,
  but the ask below. Each of Koyo's own starts (the network check's, the base's build, making
  and trying an environment, making a worktree's, keeping it, restarting it) follows its
  project's lifecycle events, starts the container, and goes on once Incus says
  `instance-ready` of it. A thread of Koyo's reads the events as they come, answering Incus's
  pings all the while: Incus 6.0.4 pings a listener every 10 seconds and lets go of one that
  leaves more than two unanswered (`internal/server/events/connections.go`), so a start that
  takes longer than that would otherwise lose them. A container that already runs (the server's boot started it, or it
  ran before Koyo's service started) is read once its project's events are followed, and is up
  to Koyo when Incus reads it as Ready. Incus forgets Ready whenever its daemon restarts
  (Incus 6.0.4 clears `volatile.last_state.ready` of every instance as it starts,
  `cmd/incusd/daemon.go`), so a container that ran through a restart reads as Running from then
  on. Koyo asks such a container's system to say it again, as root,
  `systemctl start --no-block koyo-ready.service`, whatever its exit status: a system still
  starting can't take the ask, and says it as it comes up. Then it waits for `instance-ready`
  as a start does. The wait fails at once when the container is stopped, or Incus says
  `instance-stopped` or `instance-shutdown` of it, and when nothing came within 2 minutes;
  events of other objects, and those that name none (a snapshot's, an image's, a profile's), go
  by. A container the server's boot started is waited for the same way before its start
  sequence runs. Then an exec as root, before any other but the ask, waits for the network
  online, `eth0`
  with an IPv4 address from the server (`systemd-networkd-wait-online`, at most 30 seconds),
  then the system started, `systemd-resolved` among what started
  (`systemctl is-system-running --wait`), each of which returns at once in a container that's
  up. A container that gets no address in 30 seconds isn't up: the network check says the
  address is what it lacks (6.6), and any other start says so as its failure.
- Every process the server's Koyo starts for a worktree is an exec through Incus's API (C9) as
  uid and gid 1000, in the given folder, with the environment Koyo gives it and the container's
  `HOME`, `USER` and `LOGNAME`, never the server's own environment (its `HOME`, `PATH` and
  `SHELL` aren't the container's). A terminal's exec has a terminal of its own in the container;
  the others pass input and output.
- **The environment reaches a process through a file, never a command line** (claim 13): not in
  the exec's request, which Incus would put on one (C9). Koyo writes it through Incus's files
  API into `/home/koyo/.koyo/exec`, a file of `koyo`'s alone (mode 0600) under a name that says
  nothing of it, and the process's first step, the base's `/bin/sh` with its builtins and `rm`,
  opens the file, removes it, and reads it, before anything else of the process runs. The
  request carries none of it, so `incusd forkexec`'s command line holds only what Incus sets,
  its `PATH` and `LANG`. The folder is on the container's disk, `koyo`'s alone (mode 0700), and
  Koyo makes it, and `/home/koyo/.koyo`, through the files API once, as it starts the container
  (making a worktree's, keeping it, restarting it, making and trying an environment), so it's
  there at the container's first exec, and an exec writes straight into it. Never `/tmp`: a
  container that has just started is still booting, and Debian 13 mounts a new, empty `/tmp`
  over the one on its disk (`tmp.mount`), hiding a file written before (seen on `vmi3823688`,
  2026-12-09, up to six seconds after the start).
- **The person's programs** (a terminal, a harness) run in a login shell that loads the project's
  environment (3.5), then the program. What that shell prints goes to the program's error output,
  so a harness's protocol on its output isn't broken.
- **Koyo's own git and file reads and writes** run plain, with the base's tools: no program of the
  project's runs in them (`docs/hosts.md` 12), and none waits on the project's environment.
- **A signal to a terminal** reaches the foreground job of its terminal in the container, as one
  to a terminal here reaches its process group. Exec's own signal reaches only the process it
  started, the shell (F06), so the terminal's program records its process id in the container as
  it starts, in the same folder, and a signal is a second exec that sends it to the foreground
  process group of that process's terminal.
- **Shared into each container, read-only, at the server's own paths** (so links between them
  resolve, F16): Koyo's install (its `koyo`, for the watcher of the container's git, the CLI
  chats' reporter and the splice of `mcpServers`); the
  harnesses' programs (`docs/hosts.md` 5.2); the server's repositories of the project.
- **A harness's configuration folder is the container's own**: `CLAUDE_CONFIG_DIR` is
  `/home/koyo/.claude`, and OpenCode's are under `/home/koyo`. When the container starts, and when
  the main machine's synced files change while it runs, the workspace service writes the server
  copy's synced files (5.2's list) into it through Incus, and has Koyo's own program in the
  container splice `mcpServers` into `.claude.json` under Claude's own lock, as on a host, so it
  never writes over what a running Claude writes.
- **Koyo's terminal resources** (its `TERMINFO` and shell integration, which the terminal library
  writes once per version) are written into the container each time it starts.
- **Git identity:** the container's git config has the `user.name` and `user.email` of this
  Mac's repository of the project, written when it is made.
- **Ports** a container's programs listen on are reached on the server at the container's address
  on `koyobr0`; nothing forwards them further (8).
- **A CLI chat's reports** (`koyo cli-chat report`, which says what the CLI is doing) reach the
  agent host through a socket of the container's own, which Incus proxies into it: the agent host
  serves on it the reports of that container's chats and nothing else.
- **Koyo's tools** (`koyo mcp`) aren't given to a chat in a container: they drive Koyo's window
  and, through the gateway, the person's other machines, which an agent in a container shouldn't
  reach `[decided by the owner: pending]`.

### 3.4 Resources

| | The host keeps | Containers share |
|---|---|---|
| Cores | the first | the rest: the profile pins every container to cores 1 to N-1 (none pinned on a one-core server) |
| Memory | 3 GiB | the rest: each container's limit is the total less 3 GiB, enforced |
| Disk | 20 GB | the pool, a file sized to the free disk less 20 GB when it is made |

- Incus caps each container's memory, not all of them together. When the containers together run
  the server out of memory, the kernel kills in a container: Koyo's services run with a kill order
  of -900, from the system's drop-in for the user `koyo`'s manager (3.1) `[unverified]`.
- The pool is a hard cap on what all containers together write. Its file on the server shrinks at
  the system's trim after containers go (F12).

### 3.5 A project's environment

```
.koyo/
  flake.nix     # devShells.<system>.default: the tools, from nixpkgs
  flake.lock    # pinned
  koyo.yml
```

```yaml
# .koyo/koyo.yml
install: pnpm install --frozen-lockfile   # dependencies: when the worktree's container is made
start: |                                   # each time the worktree's container starts
  pg_ctl -D "$HOME/postgres" -l "$HOME/postgres.log" start
```

- `install` and `start` are shell scripts, run in the checkout by `bash -l`. `install` must
  succeed twice in a row; `start` must return, leaving its services running.
- **The environment a process runs in** is the flake's development shell, loaded as a path
  (`nix print-dev-env path:<checkout>/.koyo`, so files not yet committed count), made each time
  the container starts and loaded by every login shell in it.
- **A worktree's environment** is the `.koyo/` of its own checkout. Cloud takes only a base that
  has one (4.1).
- **The project's snapshot** on a server is made for each `.koyo/` it is asked for, known by the
  git tree id of `.koyo/` and the base image's recipe: a stopped container
  `<project, 30>-<tree, 12>-<recipe>` in the project `koyo-environments`, made from the base,
  holding the project's repository, the flake's tools fetched, and `install` run once in a
  checkout that is then removed, so it holds the tools and warm caches, never a checkout; then a
  snapshot of it. Ones no worktree was made from in 30 days are deleted.
- **Making a worktree's container**: a copy of that snapshot (copy-on-write, F05), started; the
  missing commits fetched from the server's repository; the checkout made on its branch; the
  `.env` files written (C7), which reach the server through a repository of the making's own,
  never the project's shared one, so no other container can read a file this worktree's maker
  left unticked; Koyo's terminal resources, git identity and the harnesses' synced
  files written; `install` run; `start` run. Each step is said on the worktree's row (6.1); a
  failed step says what failed, with **Try Again**, which takes it from that step.
- **Each later start** of the container (the server's boot, **Restart Container**) makes the
  environment again from the checkout's `.koyo/` and runs `start`; a failure says so on the row.
- **Restart Container**, in a worktree's menu, stops and starts it: how a change to `.koyo/`
  reaches its own container.

### 3.6 The moves of `docs/hosts.md` 4

- **Can the server take it** (4.2): a worktree with no `.koyo/` stops the move: "fix-login has no
  .koyo/ environment. Cloud needs one." Nor does a branch another of the server's worktrees has
  (3.2).
- **The environment's snapshot** is known only once the move's snapshot (step 4) has reached the
  server (step 5), as `.koyo/` may have changed uncommitted: after step 5 the destination makes the
  snapshot of that `.koyo/` when it has none, said on the row ("Making monorepo's environment on
  vmi3823688…"), with the chats still held; its failure undoes the move as any step's does.
- **Arriving on a server**: then the container is copied from the snapshot,
  and the arrival (step 6) makes the checkout in it from the snapshot that arrived; the files of
  step 7 are the worktree's own carried ignored files, written in it through Incus; steps 8 and 9
  as today. After the turn-over the worktree's container runs `install` and `start`, said on its
  row; their failure leaves the worktree current there, saying what failed, with **Try Again**.
- **Leaving a server**: the snapshot (step 4) is made in the container, and the fetch from the
  source runs `git upload-pack` in it.
- **Parking** stops the container; **bringing a parked copy forward** (4.5) starts it, and the
  comparison and the bringing forward run in it, then `start` runs.
- A failure before step 9 deletes the container the arrival made, as an undone arrival removes
  its checkout today.

---

## 4. Setting up a project's environment [proposed]

### 4.1 When

New Worktree with Cloud chosen, for a base whose `.koyo/koyo.yml` is missing, says so and offers
**Set Up Environment** in place of **Create**. When the project has a branch `koyo/environment`
that has one, it says that too, with **Base on koyo/environment**, which picks that branch as the
base.

### 4.2 The setup

1. **Set Up Environment** opens a sheet: the project, the server, a field "Anything the agent
   should know?", and **Start**.
2. **Start** makes a worktree on the server on the branch `koyo/environment` from the base, in a
   container copied from the project's empty environment (the snapshot of a `.koyo/` with
   nothing in it, made once per project and base), with the `.env` files (C7).
3. A Claude Code chat opens in it, with full access (it touches nothing outside its container),
   given Koyo's setup brief and the person's words. The brief is model-facing text, tried against
   a real model before it is kept. It asks the agent to: find what the project needs (languages,
   package managers, services, the commands its scripts and CI run); write `.koyo/flake.nix`,
   lock it, and `.koyo/koyo.yml`; run `install` twice and `start` through `bash -l`; run the
   project's lint, type check, tests and build; start the product and show that it answers;
   never run anything against a production system (migrations, seeds, deploys), whatever the
   `.env` files point at; and say what it did, what works and what doesn't, without committing.
4. The **Environment** panel beside the chat shows `.koyo/` as it stands in the checkout: the
   install and start scripts, the packages the flake names, and the state (6.3).
5. **Save** makes the environment from the files as they stand, from scratch, as 3.5 makes a
   snapshot, then a container from it, where `install` and `start` run. When both succeed it
   commits `.koyo/` on `koyo/environment` ("Add Koyo environment"), and this Mac's repository of
   the project fetches the branch; the snapshot is kept. When one fails, the panel shows its
   output with **Send to Agent**, which puts it in the chat as the person's message.
6. After **Save**, New Worktree in Cloud offers **Base on koyo/environment** for a base without
   `.koyo/`. The person merges `koyo/environment` as they merge any branch.

### 4.3 Agents and the environment afterwards

- An agent may change `.koyo/` in any worktree. It reaches that worktree's container at its next
  start (**Restart Container**), and new worktrees once it is on their base.

---

## 5. Chats and terminals in a container [proposed]

- **A chat** starts its harness in the container (3.3) through `koyo container exec`, which the
  agent host runs as its spawn: the program and folder as arguments, the environment Koyo gives
  it (3.3) as the helper's own environment (never as arguments), which the helper gives the
  harness through a file in the container, as every process there is given its environment
  (3.3), never in Incus's request (C9); input, output and signals passed through. The harness
  gets what `docs/hosts.md` 5.2 says it is given, with its configuration folder the container's
  own (3.3).
- **A CLI chat** runs `koyo cli-chat run` on the server, which asks the agent host for the CLI's
  launch and becomes `koyo container exec` of it, with a terminal.
- **The agent host's place.** Each chat's provider has a place: this machine, or a container.
  Everything the agent host does with a chat's files goes through it: starting the harness,
  reading and writing Claude's transcripts (resuming, rewinding, a move's hand-over and take-in),
  reading and checking the worktree's files before a rewind. A container's place does each
  through Incus; its transcripts are the container's, under its `/home/koyo/.claude`. Each place
  reads a conversation its own way: this machine's through the SDK's own reading of its disk
  (`getSessionMessages`), a container's by reading the transcript's bytes through Incus and
  having the SDK build the conversation from them (a session store that loads those bytes), as
  the SDK's own reading reads only this machine's disk. A CLI chat's files of Koyo's (its
  reporter plugin, its instructions) are the container's own, under `/home/koyo`.
- **A terminal** is a login shell of `koyo`'s in the container, in the checkout, or the program it
  was asked for. `claude` typed there runs Koyo's copy, as on a host today.
- Claude Code refuses full access as root, so nothing of a worktree runs as root in its
  container; `sudo` is there for the agent and the person.

---

## 6. Screens and wording [proposed]

In the voice of the existing sheets. Draft wording.

### 6.1 The sidebar and a worktree's row

- A worktree in Cloud carries its server's name after its branch, as a host's does
  (`docs/hosts.md` 6.1).
- While its container is made, the step it's at, a spinner turning beside it: "Making
  monorepo's environment" (when the project's snapshot for its `.koyo/` is made first), "Making
  the container", "Installing dependencies", "Starting", then nothing. "Couldn't install
  dependencies" (or the step that failed), an X where the spinner turned, and under it **Try
  Again**.
- A later start that failed: "Couldn't start: start exited with 1.", an X beside it, and **Try
  Again**.
- The row's line is a line of a checklist, as Add Server's sheet's are: its words keep their
  place as its mark comes, turns into another or goes, and what's under it starts under them.
- New Worktree's chat opens once the container runs, which may be minutes later: in front while
  the person has opened nothing in the worktree, as on this Mac; else after the tabs they opened
  meanwhile, the one they're in still shown and their keys still going to it.
- Its menu has **Restart Container**.

### 6.2 New Worktree

| | |
|---|---|
| **On** | **This Mac** (chosen) or **Cloud** |
| **Server**, under Cloud | Each Linux server ready for Cloud by name; with one, it is chosen. A server that is offline, behind or not ready is dimmed, with why: "Offline", "Needs Koyo 1.9 or later", "Preparing for Cloud", "Not ready for Cloud: its containers get no network." A menu's "…" says a sheet opens, so a reason has none |
| No server | **Cloud** dimmed: "Add a Linux server in Settings → Remote Access." |
| Files | "These files git ignores go too:" and the list, each with a tick; `.env.production` and others with `prod` in their name start unticked (C7) |
| No environment | "main has no .koyo/ environment. An agent can set one up." **Set Up Environment** in place of **Create**; with `koyo/environment`: "koyo/environment has one." **Base on koyo/environment** |

### 6.3 Set Up Environment

| | |
|---|---|
| Title | "Set Up Environment for monorepo" |
| Body | "An agent finds what monorepo needs, writes it in .koyo/ and shows it runs, in a container of its own on vmi3823688. You review it and save it." |
| Field | "Anything the agent should know?" |
| Buttons | **Start**, **Cancel** |

The **Environment** panel:

| State | Text |
|---|---|
| Reading | "Reading .koyo/", a spinner turning beside it |
| Nothing written yet | "No environment yet. The agent is working." |
| Written, agent working | The scripts and packages, "The agent is working." |
| Written, agent done | The scripts and packages, **Save** |
| Saving | "Making the environment from scratch", a spinner turning beside it, and under it each step the save took, checked, and the one it's at, turning: "Making monorepo's environment" (where the server hasn't it), "Making the container", "Installing dependencies", "Starting", "Saving on koyo/environment" |
| Saved | "Saved on koyo/environment. Merge it to use it everywhere." |
| Save failed | An X on "Making the environment from scratch" and on the step that failed, the steps before it checked; under them "Couldn't make the environment: install failed." and its output, **Send to Agent** |

### 6.4 Move to

- **This Mac** when the work is elsewhere, then **Cloud** with each server as in 6.2.
- While it moves, the worktree's row says the step it's at, a spinner turning beside it:
  "Moving to vmi3823688", or "Making monorepo's environment on vmi3823688" when its
  environment is made there first. One that couldn't move says so beside an X (`docs/hosts.md`
  6.1), its words where the spinner's stood.
- A worktree with no `.koyo/`: the Move sheet says "fix-login has no .koyo/ environment. Cloud
  needs one." and **Move** is off (the menu itself can't know without reading the worktree's
  files).

### 6.5 Settings → Remote Access

- **Add Host over SSH…** reads **Add Server over SSH…**, with "A Linux server for Koyo's cloud.",
  and the section's title, "Hosts over SSH", reads "Servers over SSH". Until Koyo has read what
  it can add, the row says "Checking what this Koyo can add", a spinner turning beside it.
- A server's row says what Cloud has: "Ready for Cloud", a check beside it while the server is
  connected and current; "Preparing for Cloud" with a spinner turning beside it; or why not,
  beside an X, with **Try Again** when it isn't ready (but on a Mac, where it says so with no
  mark), as the sheet has it. A server updating says the step it's at in the same place, the
  spinner turning beside it too: "Updating to Koyo 1.9", "Installing Koyo 1.9" and the rest; one
  that couldn't says why, beside an X, with **Update**. An X goes before a spinner, as it waits on
  the person: a server whose update failed while Cloud is being prepared there, or whose Cloud
  isn't ready while it updates, has the X. What Cloud had when the server's connection last
  ended, as while it's offline or restarting, is said with no mark and no **Try Again** until
  the server says it again. A device's line keeps its words in place whatever its mark, room
  kept for one where it has none.

### 6.6 Add Server over SSH

| Step | Text |
|---|---|
| A Mac | "mini is a Mac. Koyo's cloud runs on Linux servers." The script stops |
| Koyo already there as the user | "buildbox already runs Koyo as root, from an earlier Add Host. Remove it there (~/.local/share/koyo/current/koyo remote remove buildbox), then run this again." The script stops |
| Koyo's user | "Making the user koyo, which Koyo runs as on buildbox…" |
| No Incus | "Installing Incus with apt-get…", then what the package manager says as it installs; the script answers yes to it itself (apt-get's `-y` with `DEBIAN_FRONTEND=noninteractive`, dnf's `-y`, zypper's `--non-interactive`, pacman's `--noconfirm`), and only what `sudo` asks is the person's |
| No Incus, where it can't be installed | "Koyo needs Incus on buildbox, and there's no package manager here that has it. Install Incus, then run this again." The script stops |
| Incus that doesn't answer (3.1) | "Restarting Incus, which doesn't answer on buildbox…", then what `sudo` asks; nothing where it answers already |
| Incus that doesn't start | What `systemctl` and Incus say, then "Koyo couldn't start Incus on buildbox." The script stops |
| A firewall Koyo knows (3.1) | "Letting Koyo's containers through nftables…" (or ufw, firewalld), then what `sudo` asks; nothing where it lets them through already |
| A firewall Koyo knows, that it can't change | "Koyo couldn't let its containers through nftables on buildbox." (or ufw, firewalld) The script stops |
| Waiting, in the sheet | Under the terminal, "Waiting for buildbox to join", a spinner turning beside it, which becomes a check on "buildbox joined your devices" when it joins |
| Preparing, in the sheet | "Preparing buildbox for Cloud", a spinner turning beside it, and under it each step the preparation took, checked, and the one it's at, turning: "Making storage: 260 GB, leaving 20 GB to the system", "Checking that containers get a network", "Building the base image". A step the server needs none of, as storage it has or a base already built, isn't said. Then "buildbox is ready for Cloud." with its green check over the terminal |
| Not ready, in the sheet | An X on "Preparing buildbox for Cloud" and on the step it failed at, the steps before it checked, and why under them; for a failure outside the steps, as Incus that doesn't answer, the X is on the preparation alone |
| Containers without a network, in the sheet, as behind a firewall Koyo doesn't know | An X on "Checking that containers get a network", then "Koyo's containers on buildbox get no network: something drops their requests to buildbox on koyobr0, as a firewall does. Let them through, then choose Try Again." With nftables, the two lines that do it, **Copy**, **Try Again** |
| Incus that doesn't answer the workspace service, in the sheet and the server's row (6.5) | "Incus doesn't answer on buildbox. Run Add Server over SSH again to set it up." The workspace service runs as `koyo`, which can't install or start Incus, and Add Server can, as root. **Try Again**, for when Incus comes back on its own |
| The server answers, in the sheet | The sheet knows the server by the code its command carries: this Mac's gateway says, by the code's id, the device the code admitted (`docs/remote.md` 4), whether the server joined the pool with it just now or was in the pool already, from an earlier Add Server. Either way, once the server answers, where Cloud there isn't ready, and isn't being prepared, the sheet has it prepared again from its start, once, as **Try Again** does: the script may just have repaired what kept it from being ready, as Incus that didn't answer, and the workspace service of an earlier Add Server, running all along, found that before. Ready, or being prepared, it's left as it is. Then it says Cloud's state as it changes, as on the first run; "buildbox joined your devices", checked, only when it just did |

The script calls the server by the name the person gave it, the host of the destination
(`buildbox` of `felipe@buildbox`), whatever the server calls itself; but for `koyo remote
remove`, which takes the server's own name, the one its gateway has in the pool. The sheet says
nothing of the harnesses: how Koyo's copy of each stands on the server is a chat's there to say
(`docs/hosts.md` 5.2), and the sheet is done once the server is ready for Cloud, whatever is
still being installed there.

---

## 7. What changes, and where [proposed]

| Where | What |
|---|---|
| `koyo-incus` (new) | Incus's REST API on its socket: instances (make, copy, start, stop, delete, list, config), snapshots, exec with a terminal or with input and output, its control channel (size, signals), files in and out, a project's lifecycle events, the project, pool, network and profile. Its tests against a stand-in server on a socket. |
| `koyo-host`'s enrolment | A Mac stops (C2); Koyo already running as the SSH user stops it. On Linux: the user `koyo` (C10) and its manager's drop-in; Incus installed as git is (H13), `lxcfs` started; the firewall letting the containers through (3.1); Koyo installed, switched on and joined as `koyo`. |
| `koyo-host` | `koyo container exec` (5). |
| `koyo-workspaced` (+ wire) | Cloud's facts and readiness; Koyo's Incus objects (the projects `koyo` and `koyo-environments`, the pool, the network, the profile) and the base (3.1); a place for every checkout, the server's folders or a container, which every git command and file read and write of a checkout goes through; worktrees as containers (3.2): make, list, follow, keep running, restart, remove; the server's repository following each branch; snapshots and environments (3.5); `.env` files and synced harness files written in; **Save** (4); moves into, out of and back to containers (3.6). A new protocol number. |
| `koyo-git` | Its wrapper runs git where the checkout is: here, or in a container. |
| `koyo-termd` | A terminal of a worktree in a container is an exec there with a terminal, its signals sent to its foreground job (3.3). |
| `koyo-js/koyo-agent-host` | Each provider's place (5): spawning through `koyo container exec`, Claude's transcripts (read by its own reader for every chat) and the worktree's files through Incus, no Koyo tools in a container; a container's own socket for its CLI chats' reports. |
| `koyo` (the app) | New Worktree's **On** and **Server**, the files, **Set Up Environment**, **Base on koyo/environment** (6.2, 6.3); the Environment panel; **Move to**'s Cloud (6.4); Settings and Add Server (6.5, 6.6); a worktree's row while its container is made and **Restart Container** (6.1). |
| `docs/hosts.md`, `docs/remote.md` | Point here for what this replaces. |

Each daemon whose sources change has its version settled (`script/daemon-version`).

---

## 8. Limits

- Ports a worktree's programs listen on aren't forwarded to this Mac: Koyo's browser can't open
  the product running in a container yet.
- Files, the editor and the Changes panel aren't there for a worktree in Cloud, as for any host
  (`docs/hosts.md` 8).
- In a container, chats have no Koyo tools: they would give an agent there the reach of Koyo's
  window and the person's other machines.
- No Docker in a container.
- A push from a container needs credentials the container doesn't have.
- A server runs containers, not VMs; one that can't run Incus can't be Cloud.
- A firewall Koyo doesn't know (none of 3.1's), or one that drops its containers' requests other
  than by an input chain's drop policy (a final `drop` rule, a forward chain), needs the person
  to let them through (6.6). So does firewalld, ufw or `nftables.service` turned on after Add
  Server, until Add Server runs again.
- With nftables, what else of the server the containers reach is the person's chain's to say:
  Koyo adds DHCP and DNS to it and takes nothing away.
- `firewall-cmd --reload` drops what the person changed in firewalld's running configuration
  alone, not written for good.
- Where NetworkManager manages `koyobr0`, it can put the bridge in a zone of its choosing over
  Koyo's, which Incus's documentation says can take the containers' network away; Add Server
  doesn't tell NetworkManager to leave the bridge alone.
- Debian's `nftables.service`, stopped or restarted, flushes the whole ruleset: Koyo's unit puts
  Koyo's rules back, but Incus's own tables, its NAT included, are gone until Incus applies them
  again, as when it restarts.
- Koyo's nftables unit doesn't tell the person's chains from those of an iptables firewall run
  beside `nftables.service` (through `iptables-nft`, as ufw's): one whose input chain drops gets
  Koyo's rules too, and iptables then finds its table incompatible.
- `.env` files are copied when a container is made; a change on this Mac doesn't follow.
- A change to `.koyo/` reaches a worktree's container when it restarts.
- Incus caps each container's memory, not all of them together.
- A program a chat or terminal started that outlives its process being killed outright stays in
  the container until it ends or the container restarts: Incus kills only the process it started
  (F06).
- Hooks and MCP servers synced from the main machine that name its programs or folders don't
  work in a container, as on any host (`docs/hosts.md` 8).
- Mac hosts are offered nothing new (C2).

---

## 9. Testing [proposed]

- **`koyo-incus`**, against a stand-in Incus server on a socket: each operation's request, exec's
  streams and control, a project's lifecycle events as the stand-in's model says them (an
  instance started, ready, stopped; a snapshot's, which names nothing; readiness held, forgotten
  as Incus restarts, which ends the follow, and said again; Incus's pings answered however long
  the client reads none, as the stand-in lets go of a listener that leaves them unanswered),
  errors.
- **Enrolment**, in `koyo-host`'s script tests with stand-in package managers and firewalls: Incus
  installed with each, as root and through `sudo`; the user `koyo` made once; each firewall of 3.1
  letting the containers through, as root and through `sudo`, once, Koyo's nftables unit putting
  its rules back after the ruleset is loaded again; a Mac and an earlier Koyo stop with their
  sentences.
- **Places**, with a stand-in Incus that runs execs here in a folder per container: every git
  command and file act of a checkout in a container goes through an exec with the user, folder
  and environment 3.3 gives, and no environment value reaches a command line; a terminal and a
  harness are started so; the agent host's transcripts and rewinds through its place.
- **The workspace service** against the same stand-in: making, listing, following, keeping
  running, parking, restarting and removing a worktree; the branch in the server's repository;
  the snapshot chosen by `.koyo/`'s tree id and the base's recipe; a move in and out. Nothing
  runs in a container before its system said it runs (3.3): a test holds a container's system
  starting a while, and the stand-in's wait for a container to be up fails in one whose system
  hasn't said so.
- **The app**: New Worktree's rows in each state of 6.2, the Environment panel's states.
- **Real-surface QA** on this Mac and `vmi3823688`, driven as a person. Every claim of 10 is a
  row.

---

## 10. What a person can do when this is built

Each is a claim the QA matrix has a row for.

1. Add Server over SSH on a Linux server with no Incus, whose firewall is firewalld, ufw, the
   ruleset `nftables.service` loads or none, lets its containers through that firewall, for good,
   and leaves it ready for Cloud, with the server's first core, 3 GiB and 20 GB left to the
   system, and Koyo running as the user `koyo`.
2. Add Server over SSH on a Mac stops with its sentence and changes nothing; on a server whose
   firewall Koyo doesn't know drops its containers' requests, the sheet says so with the lines
   that fix it, and **Try Again** after they're added leaves it ready.
3. New Worktree offers This Mac or Cloud, and Cloud lists the person's Linux servers by name.
4. For a project with no environment, Cloud offers Set Up Environment; the agent writes `.koyo/`,
   the panel shows it, and **Save** makes it from scratch and keeps it on `koyo/environment`,
   which this Mac's repository then has.
5. New Worktree in Cloud on a base with an environment makes a worktree whose terminal has the
   project's tools and its dependencies installed, its start script run, running as `koyo` in its
   own container.
6. A chat there works in Claude Code with no install or sign-in made there by the person; its
   edits are in the container's checkout, and it can be rewound.
7. The ticked `.env` files from this Mac's checkout are in the worktree, and none that was
   unticked.
8. Removing a worktree in Cloud deletes its container; the pool's used space is back to what it
   was, and its branch is in the server's repository.
9. A worktree moves from this Mac to Cloud and back, `git status` and its chats as
   `docs/hosts.md`'s claims 3, 4 and 6 say.
10. A worktree that left the server is a stopped container there; when it comes back, its
    dependencies are still there.
11. When the containers together run the server out of memory, the kernel kills in a container,
    and Koyo on the server keeps answering.
12. After the server restarts, the current worktrees' containers start again and run `start`.
13. No token or `.env` value shows in the server's process list while a chat or terminal runs.

---

## 11. Order of work [proposed]

| # | What | Done when |
|---|---|---|
| M0 | The `[unverified]` facts, on `vmi3823688` | Each is answered in 1.3 |
| M1 | `koyo-incus`; enrolment (a Mac stops, the user `koyo`, Incus); Koyo's Incus objects, the base image, the network check, Cloud's facts | Claims 1 and 2 |
| M2 | Places: git, files, terminals, `koyo container exec`, the agent host's place | Its tests in 9, claim 13 |
| M3 | Worktrees as containers, with environments, snapshots, `.env` and synced files, the branch followed; the app's Cloud and Server, the row, **Restart Container** | Claims 3, 5, 6, 7, 8, 11, 12 |
| M4 | Setting up an environment: the sheet, the agent's brief, the panel, **Save** | Claim 4 |
| M5 | Moves into, out of and back to containers; **Move to**'s Cloud | Claims 9, 10 |
| M6 | Real-surface QA on this Mac and `vmi3823688`; the documents of 7 | Every claim of 10 passes |

---

## 12. Unverified, and the design leans on them

M0, on `vmi3823688`: answered in 1.3 (F01 to F17, `.artifacts/cloud/m0/`), but for these, which
wait on the server's firewall letting its containers have a network:

- Nix in an unprivileged container: whether it needs nesting, whether its build sandbox works,
  and how long a development shell takes the first and second time.
- Git's own negotiation between the server's repository and a container's, both ways.
- A real project's install in a snapshot, and how long a worktree's container takes from it.
- The kill order set for the user `koyo`'s manager by a drop-in of the system's reaching its
  units' processes.

And this, read in Incus's source, not seen on a server:

- Incus 6.0.4 takes a listener of its events only once it has written the handshake's answer:
  `cmd/incusd/events.go` upgrades the connection, writing the 101, then adds the listener. An
  event that happens between Koyo reading the 101 and Incus adding the listener would be
  missed (3.3). Koyo's own starts can't be hurt: Incus says `instance-ready` only after their
  start, which Koyo asks for once the 101 has come, and the container's systemd takes far longer
  than the window. A container that already runs and doesn't read as Ready is asked to say it
  again after the read, so its `instance-ready` comes after the window too. The proper fix is
  in Incus: add the listener before writing the 101.

---

## 13. Prior art read

| What | Where |
|---|---|
| Cursor's environment setup, watched and asked | `.artifacts/research/cursor-env-setup/`, 2026-12-08; `https://cursor.com/schemas/environment.schema.json` |
| Incus: REST API, instances, exec and its websockets, storage, profiles, devices, projects, `raw.idmap` | `linuxcontainers.org/incus/docs`, read 2026-12-08 |
| Nix flakes and `nix print-dev-env` | `nix.dev`, read 2026-12-08 |
| Claude Agent SDK: `spawnClaudeCodeProcess`, `getSessionMessages`, `SessionStore` | `@anthropic-ai/claude-agent-sdk` 0.3.317's `sdk.d.ts` |
