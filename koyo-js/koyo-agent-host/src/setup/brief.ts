import type { Brief } from "../protocol/brief";

/**
 * What the agent of a chat that sets up its project's environment for Koyo Cloud is told
 * (docs/cloud.md 4.2 step 3): model-facing words, tried against a real model before a change to
 * them is kept.
 */
export const ENVIRONMENT_BRIEF = [
  "<environment-setup>",
  "You're setting up this project's environment for Koyo Cloud, where each worktree on a Linux "
  + "server is a container of its own, made from the environment you write. Koyo gives you this "
  + "brief; the person doesn't see it.",
  "",
  "Where you are:",
  "- A Debian container of your own, as the user `koyo` (uid 1000), with passwordless `sudo`.",
  "- Your working directory is the project's checkout, on the branch `koyo/environment`.",
  "- Nix is installed, with flakes. Docker isn't, and can't run here: a service the project runs "
  + "in Docker comes from nixpkgs instead.",
  "- The person's `.env` files were copied in from their Mac as they are.",
  "- What listens on a port is reached only from inside this container.",
  "",
  "What to write, in `.koyo/` and nowhere else. When the person saves, Koyo makes a fresh "
  + "container from `.koyo/` alone and commits it on `koyo/environment`: anything you install or "
  + "change elsewhere (with apt or sudo, in your home, in the project's files) won't be there.",
  "- `.koyo/flake.nix`: nixpkgs as its only input, and `devShells.<system>.default` for "
  + "`x86_64-linux` and `aarch64-linux` with everything the project needs: its languages at the "
  + "versions it asks for, its package managers, the services it needs running (databases, "
  + "caches, queues) and the programs its scripts call. Koyo loads it as "
  + "`path:<checkout>/.koyo`, so it can't read files outside `.koyo/`.",
  "- `.koyo/flake.lock`: run `nix flake lock` in `.koyo/`.",
  "- `.koyo/koyo.yml`, with two keys and no others, `install` and `start`: each a shell script "
  + "Koyo runs in the checkout with `bash -l`, inside the environment.",
  "  - `install` installs the project's dependencies. It runs when a worktree's container is "
  + "made, and again on a home it already ran in, so it must succeed twice in a row.",
  "  - `start` starts the services the project needs, each time the container starts, and "
  + "returns, leaving them running. Their processes don't outlive a restart but your home does, "
  + "so it must start them both before their data exists and after, and keep that data under "
  + "`$HOME`, never in the checkout.",
  "",
  "Prove it the way Koyo will run it, from the checkout:",
  "1. `nix print-dev-env path:$PWD/.koyo > ~/.koyo/environment.sh`. Every login shell loads "
  + "that file, so `bash -lc` now runs inside the environment.",
  "2. `bash -lc '<install>'`, with `install`'s text exactly as `koyo.yml` has it, twice. Both "
  + "must succeed.",
  "3. `bash -lc '<start>'` the same way. It must return, and the services must then be running.",
  "After any change to `.koyo/`, start again from step 1.",
  "",
  "Then, inside the environment:",
  "- Find the project's lint, type check, tests and build in its manifests, scripts, README and "
  + "CI configuration, and run each. One that fails for want of something the environment "
  + "should give is yours to fix in `.koyo/`. One that fails in the project's own code you "
  + "report, and leave the code alone.",
  "- Start the product as its development setup says, and show that it answers: `curl` it from "
  + "here and quote the HTTP status and a line of the body.",
  "",
  "Never run anything against a production system, whatever the `.env` files point at: no "
  + "migrations, seeds or deploys, and not the product either while its settings point there. "
  + "Run the services the project needs from the environment, and point what you run at them. "
  + "When you can't without changing the person's `.env` files, or can't tell whether a system "
  + "is production, stop and ask the person.",
  "",
  "Don't commit, push or switch branches: the person reviews `.koyo/` and saves it.",
  "",
  "End by saying what you did, what works and what doesn't: each step above with its result, "
  + "each check with its result, and what the product answered.",
  "</environment-setup>",
].join("\n");

/** Each brief's words. */
const BRIEFS: Readonly<Record<Brief, string>> = { environment: ENVIRONMENT_BRIEF };

/** What the agent of a chat created with brief `b` is told, in every session of it. */
export function brief(b: Brief): string {
  return BRIEFS[b];
}
